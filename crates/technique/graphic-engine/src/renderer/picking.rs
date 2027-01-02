//! Picking: what is under a screen point, from the pixels of a picking pass read back around it. Each pickable layer
//! drawn there gives its features the color of their number + 1 (24 bits, little end in red) and its ordinal in alpha
//! (`hit`); within the radius, the feature nearest to the cursor wins. The block of pixels and the cursor are in
//! device pixels, in the target's rows (from the top).
//!
//! The pixels come back a frame or two after the pass is drawn (WebGPU reads nothing back at once), and a layer of
//! tiles numbers its features tile after tile: a tile loaded or dropped meanwhile would shift the numbers. So a
//! request keeps, per layer drawn, the numbering of the frame it was drawn in (`Nodes`), and its answer names the
//! tile (the node) and the feature's index there (`Hit`). The requests in flight, their numbers and their pixels read
//! back through the GPU's memory (`isard_rhi::memory::Gpu::read`) are `Requests`'.
//!
//! The pass is drawn by `Renderer::pick_with`, each layer's lists encoded as the frame's are (`frame::encode_list`).
//! It is begun the same way on every backend (`draw_pass`): through the backend's commands
//! (`isard_rhi::encode::Commands::pass`) into the picking target (`Target`), cleared, clipped to the block, its pixels
//! read back through the GPU's memory once the commands are sent.

use super::draw::{DrawList, Pass};
use super::frame::{Encoding, HostParts, Renderer, columns_within, encode_list, write_views};
use super::graph::Listed;
use super::stencil::StencilUse;
use super::view::{Clip, Uniforms, cuts};
use isard_rhi::encode::{Backend, Commands, DepthOps, PassInto, Pipelines, RenderPass};
use isard_rhi::memory::{Buffer, Gpu, Image, Read, TargetFormat};

/// How many layers a picking pass tells apart: a layer's ordinal, from 1, goes in the alpha of its pixels
pub const LAYERS_PICKED: usize = 255;

/// The pixels read back around the cursor: the block (x0, y0, width, height), the cursor and the radius
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Its first column
    pub x0: i32,
    /// Its first row
    pub y0: i32,
    /// Its width (pixels)
    pub width: i32,
    /// Its height (pixels)
    pub height: i32,
    /// The cursor's pixel
    pub cursor: (i32, i32),
    /// Pixels from the cursor a feature is picked at
    pub radius: i32,
}

impl Block {
    /// The block around `cursor` (device pixels) inside a canvas of `size`, within `radius` device pixels (no larger
    /// than the canvas's diagonal, 0 if not a number)
    #[must_use]
    pub fn around(cursor: (i32, i32), radius: f64, size: (i32, i32)) -> Self {
        let ((x0, y0, width, height), radius) = block_around(cursor, radius, size);

        Self {
            x0,
            y0,
            width,
            height,
            cursor,
            radius,
        }
    }

    /// Bytes of its pixels (RGBA8)
    #[must_use]
    pub fn bytes(&self) -> usize {
        (self.width * self.height * 4) as usize
    }

    /// The hit in its pixels (`width × height` RGBA rows): the layer of the ordinal in `layers` (from 1) and the
    /// feature's index; None where nothing was drawn near enough
    #[must_use]
    pub fn hit(&self, pixels: &[u8], layers: &[u32]) -> Option<(u32, u32)> {
        let rect = (self.x0, self.y0, self.width, self.height);
        let [r, g, b, layer] = nearest(pixels, rect, self.cursor, self.radius)?;
        let id = u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16;

        if layer == 0 || id == 0 {
            return None;
        }

        Some((*layers.get(usize::from(layer) - 1)?, id - 1))
    }
}

/// The pixel nearest to the cursor within `radius` that holds a feature (alpha not 0); `block`: x0, y0, width,
/// height of the pixels (RGBA rows, in the target's order)
#[must_use]
pub fn nearest(pixels: &[u8], block: (i32, i32, i32, i32), cursor: (i32, i32), radius: i32) -> Option<[u8; 4]> {
    let (x0, y0, w, _) = block;
    let w = i64::from(w.max(1));
    // Squared distances in i64: a radius of 50 000 pixels squared is past i32
    let radius = i64::from(radius);
    let mut best: Option<(i64, [u8; 4])> = None;

    for (k, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let (i, j) = (k as i64 % w + i64::from(x0), k as i64 / w + i64::from(y0));
        let squared = (i - i64::from(cursor.0)).pow(2) + (j - i64::from(cursor.1)).pow(2);

        if pixel[3] != 0 && squared <= radius * radius && best.is_none_or(|(nearest, _)| squared < nearest) {
            best = Some((squared, *pixel));
        }
    }

    best.map(|(_, pixel)| pixel)
}

/// The block of pixels around the cursor (device pixels, in the target's rows) inside a canvas of `size`, and the
/// radius in device pixels: `radius` (device pixels) no larger than the canvas's diagonal, 0 if not a number
#[must_use]
pub fn block_around(cursor: (i32, i32), radius: f64, size: (i32, i32)) -> ((i32, i32, i32, i32), i32) {
    let diagonal = f64::from(size.0).hypot(f64::from(size.1)).ceil();
    let r = radius.max(0.0).min(diagonal).round() as i32;
    let (px, py) = cursor;
    let (x0, y0) = (px.saturating_sub(r).max(0), py.saturating_sub(r).max(0));
    let (x1, y1) = (
        px.saturating_add(r).min(size.0 - 1),
        py.saturating_add(r).min(size.1 - 1),
    );

    ((x0, y0, x1 - x0 + 1, y1 - y0 + 1), r)
}

impl Block {
    /// Its first column and row, its width and height, as a pass is clipped to it and a read takes it
    #[must_use]
    pub fn rect(&self) -> [u32; 4] {
        [self.x0, self.y0, self.width, self.height].map(|n| n.max(0).cast_unsigned())
    }
}

/// The picking pass's target: four channels of 8 bits (a feature's number, its layer's ordinal) and a depth with its
/// stencil (the blocks of extrusions hide one another, the hills what lies behind them), the canvas's size
pub struct Target {
    color: Image,
    depth: Image,
    size: (u32, u32),
}

impl Target {
    /// `target` made again by the GPU's memory at `size` when it is not of that size: the target to draw into
    ///
    /// # Errors
    ///
    /// The memory cannot make it
    pub fn at<'t>(target: &'t mut Option<Self>, gpu: &dyn Gpu, size: (u32, u32)) -> Result<&'t Self, String> {
        if target.as_ref().is_none_or(|t| t.size != size) {
            *target = None;
            *target = Some(Self {
                color: gpu.target(TargetFormat::Packed, size)?,
                depth: gpu.target(TargetFormat::Depth, size)?,
                size,
            });
        }

        target.as_ref().ok_or_else(|| "the picking target".to_owned())
    }

    /// The pixels of `block` asked of `gpu`'s memory once the pass is drawn (`draw_pass`): read back after the commands
    /// that drew it, taken through `pixels`
    #[must_use]
    pub fn read(&self, gpu: &dyn Gpu, block: &Block) -> Read {
        let [x, y, width, height] = block.rect();

        gpu.read(&self.color, (x, y, width, height))
    }
}

/// The picking pass on any backend: begun through `commands` into `target`, cleared, clipped to `block`, its layers
/// drawn by `draw`; its pixels then asked of the memory (`Target::read`)
///
/// # Errors
///
/// The target gone from the memory, a pass the backend cannot begin, or `draw`'s error
pub fn draw_pass<P: Pipelines, C: Commands<P>>(
    commands: &mut C,
    target: &Target,
    block: &Block,
    draw: impl for<'p> FnOnce(&mut C::Pass<'p>) -> Result<(), String>,
) -> Result<(), String> {
    let into = PassInto {
        colors: &[&target.color],
        layer: 0,
        load: false,
        keep_colors: true,
        viewport: None,
        depth: Some((
            &target.depth,
            DepthOps {
                load: false,
                keep: false,
            },
        )),
        mips: &[],
    };

    commands.pass(&into, |pass| {
        pass.scissor(Some(block.rect()));
        draw(pass)
    })?
}

/// A layer's numbering of its features in a picking pass: per node (a tile) its first number, in increasing order, as
/// the frame drew them
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nodes(pub Vec<(u32, u32)>);

impl Nodes {
    /// The node holding number `index` and the index there; None before the first node
    #[must_use]
    pub fn locate(&self, index: u32) -> Option<(u32, u32)> {
        let after = self.0.partition_point(|&(first, _)| first <= index);
        let &(first, node) = self.0.get(after.checked_sub(1)?)?;

        Some((node, index - first))
    }
}

/// A feature picked: its layer, the node holding it in a layer of tiles (None for a layer numbering its features
/// once), its index there
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The layer's id
    pub layer: u32,
    /// The tile holding it, in a layer of tiles
    pub node: Option<u32>,
    /// Its index in the node, else in the layer
    pub index: u32,
}

/// A picking pass drawn: per ordinal - 1, the layer drawn and its numbering then (None: its features numbered once),
/// the block of pixels read back through the GPU's memory
pub struct Drawn {
    /// The layers drawn, by ordinal - 1, and their numbering when drawn
    pub layers: Vec<(u32, Option<Nodes>)>,
    /// The pixels around the point
    pub block: Block,
    /// Their read back
    pub read: Read,
}

impl Drawn {
    /// The feature `pixels` (the block's, read back) show nearest to the point, numbered as when drawn
    #[must_use]
    pub fn hit(&self, pixels: &[u8]) -> Option<Hit> {
        let ids: Vec<u32> = self.layers.iter().map(|(id, _)| *id).collect();
        let (layer, index) = self.block.hit(pixels, &ids)?;
        let nodes = self
            .layers
            .iter()
            .find(|(id, _)| *id == layer)
            .and_then(|(_, nodes)| nodes.as_ref());

        match nodes {
            Some(nodes) => nodes.locate(index).map(|(node, index)| Hit {
                layer,
                node: Some(node),
                index,
            }),
            None => Some(Hit {
                layer,
                node: None,
                index,
            }),
        }
    }
}

/// Requests in flight at most: an older one is given up past them
pub const IN_FLIGHT: usize = 8;

/// The picking requests in flight, each `T` what its backend keeps to answer it, under a number never 0
pub struct Requests<T> {
    pending: Vec<(u32, T)>,
    next: u32,
}

impl<T> Default for Requests<T> {
    fn default() -> Self {
        Self {
            pending: Vec::new(),
            next: 0,
        }
    }
}

impl<T> Requests<T> {
    /// `request` in flight under a new number, the oldest given up past `IN_FLIGHT`
    pub fn push(&mut self, request: T) -> u32 {
        self.next = self.next.wrapping_add(1).max(1);
        if self.pending.len() >= IN_FLIGHT {
            self.pending.remove(0);
        }
        self.pending.push((self.next, request));

        self.next
    }

    /// Request `id` taken out of flight; None if given up or unknown
    pub fn take(&mut self, id: u32) -> Option<T> {
        let at = self.pending.iter().position(|(i, _)| *i == id)?;

        Some(self.pending.remove(at).1)
    }

    /// Request `id` put back in flight, its answer not there yet: at its age, the oldest being given up first (`push`)
    pub fn put_back(&mut self, id: u32, request: T) {
        let at = self.pending.partition_point(|&(other, _)| other < id);

        self.pending.insert(at, (id, request));
    }
}

/// The pixels of `drawn` once the GPU's memory has them: None while on their way, empty for a request without a pass
/// drawn (answered from the ground alone); an error when they could not be read, for the application to report before
/// it answers from the ground alone
#[must_use]
pub fn pixels(gpu: &dyn Gpu, drawn: Option<&Drawn>) -> Option<Result<Vec<u8>, String>> {
    drawn.map_or_else(|| Some(Ok(Vec::new())), |drawn| gpu.take(&drawn.read))
}

impl<B: Backend> Renderer<B> {
    /// What is under a screen point: the pickable `layers` drawn in the picking pass (`Pass::Pick`), each feature in
    /// the color of its number and its layer's ordinal (its place in `layers`, from 1) in alpha, over the relief's
    /// depth (`ground`: the hills hide what lies behind them), into the picking target of `size`; the pixels of `block`
    /// on their way back through the memory (`Gpu::take`, then `Block::hit`). Drawn from `view`, cut by `clip`, and
    /// again from each of the `copies` of the world for the lists that repeat on them (`Layering::repeats`)
    ///
    /// # Errors
    ///
    /// More layers than ordinals, a module or a pipeline the backend does not make
    pub fn pick<V: Uniforms>(
        &mut self,
        backend: &B,
        views: (&V, &[V], &Clip),
        lists: (Option<Listed<'_>>, &[Listed<'_>]),
        pixels: ((u32, u32), &Block),
    ) -> Result<Read, String> {
        self.pick_with(backend, views, lists, pixels, &())
    }

    /// `pick`, the layers the host draws itself (`draw::Placeholder`, in their place among `layers`) drawn by `host`
    ///
    /// # Errors
    ///
    /// As `pick`
    pub fn pick_with<'f, V: Uniforms, H>(
        &mut self,
        backend: &'f B,
        (view, copies, clip): (&V, &[V], &Clip),
        (ground, layers): (Option<Listed<'_>>, &[Listed<'_>]),
        (size, block): ((u32, u32), &Block),
        host: &H,
    ) -> Result<Read, String>
    where
        H: for<'p> HostParts<<B::Commands<'f> as Commands<B::Pipelines>>::Pass<'p>>,
    {
        let memory = backend.memory();
        let clipped = cuts(clip);

        write_pick_views(
            memory,
            &mut self.pick_views,
            (std::iter::once(view).chain(copies), clip),
            layers.len(),
        )?;
        for (material, _) in ground.iter().chain(layers).flat_map(|listed| listed.list.runs()) {
            self.materials
                .make(backend.pipelines(), (material, Pass::Pick), (1, clipped))?;
        }

        let target = Target::at(&mut self.pick_target, memory, size)?;
        let mut commands = backend.commands()?;
        let (views, materials) = (&self.pick_views, &self.materials);
        // The views written for one copy of the world: one a layer, one at least
        let ordinals = layers.len().max(1);

        draw_pass(&mut commands, target, block, |pass| {
            // One for the whole pass: a layer leaving its own values in the stencil (a 3D Tiles layer, its tiles'
            // levels) has it cleared for the next
            let mut stencil = StencilUse::within(block.rect());
            // The relief's depth drawn with the first layer's views, each layer with its own
            let drawn = ground
                .iter()
                .map(|ground| (ground, 0))
                .chain(layers.iter().enumerate().map(|(place, layer)| (layer, place)));

            for (listed, place) in drawn {
                // A layer of the swipe in the columns it shows in, within the block
                let shown = listed
                    .layering
                    .columns
                    .map_or(block.rect(), |columns| columns_within(columns, block.rect()));

                if shown[2] == 0 {
                    continue;
                }
                stencil.scissor(pass, Some(shown));

                let repeated = if listed.layering.repeats { copies.len() } else { 0 };

                for copy in 0..=repeated {
                    let view = views.get(copy * ordinals + place).ok_or("a picking pass's views")?;

                    if let Some(part) = listed.resources.backend() {
                        host.draw(pass, part, Pass::Pick, view);
                        continue;
                    }

                    let encoding = Encoding {
                        pipelines: materials,
                        samples: 1,
                        clipped,
                        view,
                    };

                    encode_list(
                        pass,
                        &mut stencil,
                        (listed.list, listed.resources),
                        (Pass::Pick, &encoding),
                    )?;
                }
            }

            Ok(())
        })?;

        let read = target.read(memory, block);

        backend.submit(commands)?;

        Ok(read)
    }
}

/// Whether `list` draws colors in `pass` (in a picking pass: a layer's features, not the relief's depth alone): such a
/// list takes the next ordinal of the picking pass's views
#[must_use]
pub fn draws_colors(list: &DrawList, pass: Pass) -> bool {
    list.runs()
        .any(|(material, _)| material.steps(pass).iter().any(|step| step.colors))
}

/// Whether `listed` takes the next ordinal of a picking pass's views: a layer drawing colors there, or a part the host
/// draws there itself (`HostParts`); the relief's depth alone takes none
#[must_use]
pub fn takes_ordinal(listed: &Listed<'_>) -> bool {
    listed.resources.backend().is_some() || draws_colors(listed.list, Pass::Pick)
}

/// The uniforms of a picking pass drawn from each of `views` in turn: for each, one for each of `layers` layers with
/// its ordinal, from 1; one at least, the relief's depth's
pub(super) fn write_pick_views<'v, V: Uniforms + 'v>(
    memory: &dyn Gpu,
    buffers: &mut Vec<Buffer>,
    (views, clip): (impl IntoIterator<Item = &'v V>, &Clip),
    layers: usize,
) -> Result<(), String> {
    let last = u8::try_from(layers.max(1)).map_err(|_| "more than 255 layers picked")?;

    write_views(
        memory,
        buffers,
        views
            .into_iter()
            .flat_map(|view| (1..=last).map(move |ordinal| view.uniforms((ordinal, false), clip))),
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_hit_within_the_radius_wins() {
        // A 3 × 3 block from (10, 20), the cursor in its middle
        let mut pixels = vec![0u8; 9 * 4];

        // A corner (distance² 2) and the pixel right of the cursor (distance² 1)
        pixels[0..4].copy_from_slice(&[1, 0, 0, 1]);
        pixels[5 * 4..6 * 4].copy_from_slice(&[2, 0, 0, 1]);
        assert_eq!(nearest(&pixels, (10, 20, 3, 3), (11, 21), 1), Some([2, 0, 0, 1]));
        // Radius 0: the cursor's pixel only, empty
        assert_eq!(nearest(&pixels, (10, 20, 3, 3), (11, 21), 0), None);

        let block = Block {
            x0: 10,
            y0: 20,
            width: 3,
            height: 3,
            cursor: (11, 21),
            radius: 1,
        };

        // Feature 2 (id 2 = index 1) of the first layer drawn
        assert_eq!(block.hit(&pixels, &[7, 9]), Some((7, 1)));
        assert_eq!(block.bytes(), 36);
        // An ordinal past the layers drawn: no hit
        pixels[5 * 4 + 3] = 5;
        assert_eq!(block.hit(&pixels, &[7, 9]), None);
    }

    #[test]
    fn a_number_is_located_in_the_node_drawn_with_it() {
        let nodes = Nodes(vec![(0, 7), (3, 2), (3, 9), (10, 4)]);

        assert_eq!(nodes.locate(0), Some((7, 0)));
        assert_eq!(nodes.locate(2), Some((7, 2)));
        // A node of no feature (3..3) holds nothing
        assert_eq!(nodes.locate(3), Some((9, 0)));
        assert_eq!(nodes.locate(12), Some((4, 2)));
        assert_eq!(Nodes::default().locate(0), None);
    }

    #[test]
    fn requests_past_those_in_flight_give_up_the_oldest() {
        let mut requests = Requests::default();
        let ids: Vec<u32> = (0..=IN_FLIGHT).map(|k| requests.push(k)).collect();

        assert_eq!(requests.take(ids[0]), None);
        assert_eq!(requests.take(ids[1]), Some(1));
        assert_eq!(requests.take(ids[1]), None);
        requests.put_back(ids[2], 2);
        assert_eq!(requests.take(ids[2]), Some(2));
        assert!(ids.iter().all(|&id| id != 0));
    }

    #[test]
    fn a_request_put_back_keeps_its_age() {
        let mut requests = Requests::default();
        let ids: Vec<u32> = (0..IN_FLIGHT).map(|i| requests.push(i)).collect();
        let oldest = requests.take(ids[0]).expect("in flight");

        requests.put_back(ids[0], oldest);
        requests.push(IN_FLIGHT);
        assert_eq!(requests.take(ids[0]), None, "the oldest, given up");
        assert_eq!(requests.take(ids[1]), Some(1));
    }

    #[test]
    fn the_radius_stays_within_the_canvas() {
        let size = (300, 200);

        assert_eq!(block_around((10, 20), 2.0, size), ((8, 18, 5, 5), 2));
        // Clipped at the edges of the canvas
        assert_eq!(block_around((0, 199), 3.0, size), ((0, 196, 4, 4), 3));
        // Infinite, huge, negative or not a number: at most the diagonal, the block the canvas at most
        for radius in [f64::INFINITY, 1e12, 50_000.0] {
            let ((x0, y0, w, h), r) = block_around((150, 100), radius, size);

            assert_eq!((x0, y0, w, h, r), (0, 0, 300, 200, 361), "{radius}");
        }
        assert_eq!(block_around((10, 20), f64::NAN, size), ((10, 20, 1, 1), 0));
        assert_eq!(block_around((10, 20), -4.0, size), ((10, 20, 1, 1), 0));

        // A radius whose square is past i32 still finds the pixel
        let mut pixels = vec![0u8; 4];

        pixels[3] = 1;
        assert_eq!(
            nearest(&pixels, (0, 0, 1, 1), (40_000, 40_000), 60_000),
            Some([0, 0, 0, 1])
        );
        assert_eq!(nearest(&pixels, (0, 0, 1, 1), (40_000, 40_000), 50_000), None);
    }
}
