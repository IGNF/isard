//! A point cloud's draws without a GPU: its nodes' points (`lidar::points` vertices, `STRIDE` bytes each) drawn as
//! quads, an instance each (`Material::Points`, `points.wgsl`): colored by their RGB, their class (a palette, which also
//! hides classes), their altitude or their intensity (a ramp), sized in pixels or by the spacing of their level, square
//! or round; each its handle in the picking pass. A slot of uniforms a node drawn (its matrix, its vertical, its
//! spacing), the look's uniforms, the palette and the ramp held in the GPU's memory.
//!
//! Eye-Dome Lighting (EDL, `edl.wgsl`), when the style asks for it, shades them by the depth of their neighbours on
//! screen: the points are drawn lit into targets of their own before the frame (`Pass::Offscreen`: their colors, their
//! depth packed, `draw::OFFSCREEN`), then laid over the frame with their depth (`Material::Edl`), still hidden by the
//! relief and the buildings.

use crate::Frame;
use glam::{DMat4, DVec3};
use isard_graphic_engine::renderer::draw::{DrawList, Material, Pass, Passes, Span};
use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::view::clip_matrix;
use isard_lidar::stream::{ColorBy, Style};
use isard_rhi::memory::{Buffer, Gpu, Image, Table, TableFormat, TargetFormat};
use isard_rhi::memory::{Group, Handle};

/// Bytes between the slots of the nodes' uniforms
const SLOT: usize = isard_rhi::memory::UNIFORM_SLOT as usize;
/// Bytes of a node's uniforms, as a slot binds them
pub const NODE_UNIFORMS: u64 = size_of::<NodeUniforms>() as u64;
/// Classes a palette colors
const CLASSES: u32 = 256;

const _: () = assert!(size_of::<NodeUniforms>() <= SLOT, "a node's uniforms fit in its slot");

/// How the points of a draw look
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The attribute the color comes from
    pub color_by: ColorBy,
    /// CSS pixels: the size, or the smallest with `adaptive`
    pub size: f64,
    /// CSS pixels: the largest with `adaptive`
    pub max_size: f64,
    /// Sizes following the spacing of the points (from `size` to `max_size`), else fixed at `size`
    pub adaptive: bool,
    /// Discs rather than squares
    pub round: bool,
    /// The range of the altitudes (elevation) or intensities mapped onto the ramp
    pub range: [f64; 2],
}

impl Look {
    /// The look of a cloud's `style`: colored by RGB when its files have colors (`rgb`), else by class, unless the style
    /// says; the range of its ramp the style's, else the files' altitudes (`altitudes`, metres: 0 to 100 without) or
    /// the first node's intensities (`intensities`: the whole of 16 bits without)
    #[must_use]
    pub fn of(style: &Style, rgb: bool, altitudes: Option<[f64; 2]>, intensities: Option<[f64; 2]>) -> Self {
        let color_by = style
            .color_by
            .unwrap_or(if rgb { ColorBy::Rgb } else { ColorBy::Classification });
        let given = |range: [f64; 2], fallback: [f64; 2]| {
            if range.iter().all(|v| v.is_finite()) {
                range
            } else {
                fallback
            }
        };
        let range = match color_by {
            ColorBy::Elevation => given(style.elevation, altitudes.unwrap_or([0.0, 100.0])),
            ColorBy::Intensity => given(style.intensity, intensities.unwrap_or([0.0, 65535.0])),
            _ => [0.0, 1.0],
        };

        Self {
            color_by,
            size: style.size,
            max_size: style.max_size,
            adaptive: style.adaptive,
            round: style.round,
            range,
        }
    }
}

/// One node of points to draw: the matrix of its anchor, the vertical there (ECEF axes), the altitude of the anchor,
/// the spacing of its points in pixels at a unit of distance (0: fixed size), its points
pub struct Draw {
    /// Model-view-projection of the anchor's local frame (relative to the camera)
    pub matrix: DMat4,
    /// The anchor's frame in the view's local frame (the clipping volume's)
    pub local: DMat4,
    /// The vertical at its anchor (ECEF axes)
    pub up: DVec3,
    /// The altitude of its anchor (the file's vertical datum, metres)
    pub base: f64,
    /// The spacing of its points in pixels at a unit of distance (0: fixed size)
    pub spacing: f64,
    /// The handle of its first point in the picking pass
    pub first: u32,
    /// Its points
    pub count: u32,
}

impl Draw {
    /// A node drawn from `view`: its anchor (ECEF), the vertical there and the anchor's altitude (`at`), the spacing of
    /// its cloud's root (metres) and its level in the octree (the spacing halved at each level), the latitude of its
    /// center; the handle of its first point in the picking pass and its points (`points`)
    #[must_use]
    pub fn of(
        view: &isard_map::camera::View,
        (anchor, up, base): (DVec3, DVec3, f64),
        (root_spacing, level, lat): (f64, u32, f64),
        (first, count): (u32, u32),
    ) -> Self {
        let local = view.ecef_matrix(anchor);
        let spacing = root_spacing / f64::from(1u32 << level.min(31));

        Self {
            matrix: view.view_proj * local,
            local,
            up,
            base,
            spacing: spacing * view.pixels_per_metre(lat) * view.center_distance,
            first,
            count,
        }
    }
}

/// A node's uniforms (`points.wgsl`'s `Node`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct NodeUniforms {
    matrix: [f32; 16],
    local: [f32; 16],
    up: [f32; 4],
    spacing: [f32; 4],
}

/// The look's uniforms (`points.wgsl`'s `Look`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LookUniforms {
    size: [f32; 4],
    range: [f32; 4],
    viewport: [f32; 4],
}

/// The handle of the EDL's draw over the frame (the nodes' are their places)
pub const EDL: Handle = Handle(u32::MAX);

/// The targets of the lit points at the canvas's size: their colors and their depth packed, a depth
struct Lit {
    colors: [Image; 2],
    depth: Image,
    size: (u32, u32),
}

/// A layer's points: its palette and ramp, its uniforms (the look's, a slot a node, the EDL's), the nodes drawn this
/// frame, the targets of its lit points while the style asks for EDL
pub struct PointDraws {
    palette: Table,
    ramp: Table,
    look: Buffer,
    /// The EDL's uniforms: the view's near and far, the strength, the radius (device pixels)
    edl: Buffer,
    lit: Option<Lit>,
    /// The nodes' slots and how many it holds
    nodes: Option<(Buffer, usize)>,
    bytes: Vec<u8>,
    list: DrawList,
}

impl PointDraws {
    /// Every class shown in grey, a grey ramp, until the layer's style is set
    ///
    /// # Errors
    ///
    /// When the GPU cannot make its tables
    pub fn new(gpu: &dyn Gpu) -> Result<Self, String> {
        let made = Self {
            palette: gpu.grid(TableFormat::Rgba8, (CLASSES, 1))?,
            ramp: gpu.grid(TableFormat::Rgba8, (RAMP_TEXELS as u32, 1))?,
            look: gpu.uniforms(size_of::<LookUniforms>() as u64),
            edl: gpu.uniforms(16),
            lit: None,
            nodes: None,
            bytes: Vec::new(),
            list: DrawList::default(),
        };

        // The default classes and ramp, until the page or the application sets its style
        made.set_palette(gpu, &isard_lidar::style::palette(&[]));
        made.set_ramp(
            gpu,
            &isard_lidar::style::ramp_texels(&isard_lidar::style::ELEVATION_RAMP),
        );

        Ok(made)
    }

    /// The colors of the 256 classes (RGBA, alpha 0 hides the class); no more than it holds
    pub fn set_palette(&self, gpu: &dyn Gpu, rgba: &[u8]) {
        if let Some(rgba) = rgba.get(..CLASSES as usize * 4) {
            gpu.write_table(&self.palette, rgba);
        }
    }

    /// The ramp of the altitudes (`RAMP_TEXELS` RGBA texels); no more than it holds
    pub fn set_ramp(&self, gpu: &dyn Gpu, rgba: &[u8]) {
        if let Some(rgba) = rgba.get(..RAMP_TEXELS * 4) {
            gpu.write_table(&self.ramp, rgba);
        }
    }

    /// Writes the frame's draws (their uniforms, a slot each) and the look, and lists them: a node's points, a quad
    /// each, in the frame and the picking pass; `edl`: its strength and radius (device pixels) when the style asks for
    /// it, the points then lit into the layer's targets (made at the canvas's size) and laid over the frame
    pub fn prepare(&mut self, frame: &Frame, look: &Look, draws: &[Draw], edl: Option<(f64, f64)>) {
        let gpu = frame.gpu;
        let ratio = frame.pixel_ratio;
        let viewport = (frame.camera.size.0 * ratio, frame.camera.size.1 * ratio);
        let [lo, hi] = look.range;
        let hi = if hi > lo { hi } else { lo + 1.0 };

        gpu.write(
            &self.look,
            0,
            bytemuck::bytes_of(&LookUniforms {
                size: [
                    (look.size * ratio) as f32,
                    (look.max_size.max(look.size) * ratio) as f32,
                    look.color_by as u32 as f32,
                    1.0,
                ],
                range: [
                    lo as f32,
                    hi as f32,
                    if look.round { 1.0 } else { 0.0 },
                    (viewport.0 / 2.0) as f32,
                ],
                viewport: [(viewport.1 / 2.0) as f32, 0.0, 0.0, 0.0],
            }),
        );
        self.bytes.clear();
        for draw in draws {
            let spacing = if look.adaptive { draw.spacing * ratio } else { 0.0 };
            let uniforms = NodeUniforms {
                matrix: clip_matrix(&draw.matrix),
                local: draw.local.as_mat4().to_cols_array(),
                up: [draw.up.x as f32, draw.up.y as f32, draw.up.z as f32, draw.base as f32],
                spacing: [spacing as f32, draw.first as f32, 0.0, 0.0],
            };

            self.bytes.extend_from_slice(bytemuck::bytes_of(&uniforms));
            self.bytes.resize(self.bytes.len().next_multiple_of(SLOT), 0);
        }

        let slots = draws.len().max(1);

        if self.nodes.as_ref().is_none_or(|(_, held)| *held < slots) {
            let held = slots.next_power_of_two();

            self.nodes = Some((gpu.uniforms((held * SLOT) as u64), held));
        }
        if let Some((nodes, _)) = &self.nodes
            && !self.bytes.is_empty()
        {
            gpu.write(nodes, 0, &self.bytes);
        }

        let lit = if let Some(edl) = edl.filter(|_| !draws.is_empty()) {
            self.light(frame, edl)
        } else {
            self.lit = None;

            false
        };
        let material = Material::Points { lit };

        self.list.clear(if draws.is_empty() {
            Passes::NONE
        } else {
            material.passes().with(Pass::Color)
        });
        for (k, draw) in draws.iter().enumerate() {
            let handle = Handle(k as u32);

            self.list
                .push_spans(material, (handle, handle), [Span::instances((0, draw.count), (0, 4))]);
        }
        // Laid over the frame: a triangle over the screen
        if lit {
            self.list
                .push_spans(Material::Edl, (EDL, EDL), [Span::instances((0, 1), (0, 3))]);
        }
    }

    /// The EDL's uniforms written and its targets made at the canvas's size (kept while it is the same); whether they
    /// are there (a canvas past the GPU's largest texture: the points drawn unlit)
    fn light(&mut self, frame: &Frame, (strength, radius): (f64, f64)) -> bool {
        let gpu = frame.gpu;
        let size = frame.canvas;
        let view = frame.view;

        gpu.write(
            &self.edl,
            0,
            bytemuck::cast_slice(&[view.near as f32, view.far as f32, strength as f32, radius as f32]),
        );
        if self.lit.as_ref().is_none_or(|lit| lit.size != size) {
            let made = (|| -> Result<Lit, String> {
                Ok(Lit {
                    colors: [
                        gpu.target(TargetFormat::Packed, size)?,
                        gpu.target(TargetFormat::Packed, size)?,
                    ],
                    depth: gpu.target(TargetFormat::DepthAlone, size)?,
                    size,
                })
            })();

            self.lit = made.ok();
        }

        self.lit.is_some()
    }

    /// The targets its lit points are drawn into (`Pass::Offscreen`), while the style asks for EDL
    #[must_use]
    pub fn target(&self) -> Option<Target<'_>> {
        self.lit.as_ref().map(|lit| Target {
            colors: lit.colors.iter().collect(),
            depth: Some(&lit.depth),
            layer: 0,
            load_colors: false,
            keep_colors: true,
            depth_ops: isard_rhi::encode::DepthOps::default(),
        })
    }

    /// The EDL's group (0, `Material::Edl`): its uniforms, the lit points' colors and depth packed
    #[must_use]
    pub fn edl_group(&self) -> Option<Group<'_>> {
        let lit = self.lit.as_ref()?;

        Some(Group::new(
            &self.edl,
            &[Some(lit.colors[0].object()), Some(lit.colors[1].object())],
        ))
    }

    /// The draw list of the frame: the `k`-th node drawn's points named by handle `k`
    #[must_use]
    pub const fn list(&self) -> &DrawList {
        &self.list
    }

    /// The group of the `k`-th node drawn (1): its slot of the nodes' uniforms, the look's, the palette, the ramp
    #[must_use]
    pub fn group(&self, k: usize) -> Option<Group<'_>> {
        let (nodes, held) = self.nodes.as_ref()?;

        (k < *held).then(|| {
            Group::new(
                nodes,
                &[
                    Some(self.look.object()),
                    Some(self.palette.object()),
                    Some(self.ramp.object()),
                ],
            )
            .at((k * SLOT) as u32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::Camera;
    use isard_rhi::memory::Numbers;

    /// A node of `count` points at the camera's center
    fn node(view: &isard_map::camera::View, count: u32) -> Draw {
        Draw::of(
            view,
            (DVec3::new(6_378_137.0, 0.0, 0.0), DVec3::X, 0.0),
            (1.0, 0, 0.0),
            (0, count),
        )
    }

    /// The draws of `nodes` nodes prepared, with EDL or not: their list
    fn prepared(nodes: u32, edl: Option<(f64, f64)>) -> (Numbers, PointDraws) {
        let gpu = Numbers::default();
        let mut draws = PointDraws::new(&gpu).expect("the tables");
        let camera = Camera::new(0.0, 0.0, 15.0);
        let view = camera.view();
        let frame = Frame {
            gpu: &gpu,
            camera: isard_map::camera::visible::layer_camera(&camera, &view),
            view: &view,
            sun: None,
            pixel_ratio: 1.0,
            relief: None,
            drape: None,
            night: 0.0,
            canvas: (64, 32),
            effect_ids: false,
            now: 0.0,
            float_targets: true,
            images: isard_graphic_engine::renderer::frame::FrameImages::default(),
        };
        let look = Look::of(&Style::default(), true, None, None);
        let draws_of: Vec<Draw> = (1..=nodes).map(|n| node(&view, n * 10)).collect();

        draws.prepare(&frame, &look, &draws_of, edl);

        (gpu, draws)
    }

    #[test]
    fn a_node_a_draw_in_the_frame_and_the_picking_pass() {
        let (_gpu, draws) = prepared(3, None);
        let list = draws.list();

        assert!(list.draws_in(Pass::Color) && list.draws_in(Pass::Pick) && !list.draws_in(Pass::Offscreen));
        assert_eq!(list.count(), 3);
        assert!(
            list.draws()
                .iter()
                .all(|d| d.material == Material::Points { lit: false })
        );
        assert!(draws.target().is_none());
        // Each node's slot of uniforms its own, past those held none
        assert_eq!(draws.group(2).and_then(|g| g.offset), Some(2 * SLOT as u32));
        assert!(draws.group(4).is_none());
    }

    #[test]
    fn lit_the_points_go_off_the_frame_then_the_edl_over_it() {
        let (_gpu, draws) = prepared(2, Some((1.0, 1.4)));
        let list = draws.list();

        assert!(list.draws_in(Pass::Offscreen) && list.draws_in(Pass::Pick) && list.draws_in(Pass::Color));
        assert_eq!(list.count(), 3);
        assert!(
            list.draws()[..2]
                .iter()
                .all(|d| d.material == Material::Points { lit: true })
        );
        assert_eq!(list.draws()[2].material, Material::Edl);
        assert_eq!(list.draws()[2].bindings, EDL);
        assert_eq!(
            draws.target().map(|t| t.colors.len()),
            Some(isard_graphic_engine::renderer::draw::OFFSCREEN.0)
        );
        assert!(draws.edl_group().is_some());
    }

    #[test]
    fn no_node_no_draw() {
        let (_gpu, draws) = prepared(0, Some((1.0, 1.4)));

        assert_eq!(draws.list().passes, Passes::NONE);
        assert!(draws.target().is_none());
    }
}
