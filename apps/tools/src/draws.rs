//! `isard draws`: the renderer's contract as text. Two layers (a grid of buildings,
//! `isard_layers::city::extrusion::ExtrusionLayer`, and points beside them, `isard_layers::feature_layers::circles::CircleLayer`) made and prepared for a
//! camera's frame as any backend has them prepared, into a GPU's memory that is only a ledger here (`Ledger`, the port
//! `isard_rhi::memory::Gpu`: each object a number); then what a backend gets of them: each layer's draw list
//! (`isard_graphic_engine::renderer::draw::DrawList`: each draw's material, the passes it takes part in, its spans, its mesh and bindings
//! by the objects' numbers) and the frame walked from its graph (`isard_graphic_engine::renderer::frame::walk` over
//! `isard_graphic_engine::renderer::graph::FRAME`: each pass, its target, its parts and their lists). wgpu, Metal or another API draws
//! the frame from this alone.
//!
//!   isard draws [--center <lon,lat>] [--zoom <z>] [--pitch <deg>] [--bearing <deg>] [--size <w>x<h>] [--blocks <n>]

use crate::Args;
use glam::DVec2;
use isard_geodesy::crs::lon_lat;
use isard_graphic_engine::renderer::draw::{Bindings, DrawList, Pass, Resources};
use isard_graphic_engine::renderer::feature_tables::FLOATS;
use isard_graphic_engine::renderer::frame::FrameImages;
use isard_graphic_engine::renderer::frame::{Scene, SceneAnalyses, Targets, walk};
use isard_graphic_engine::renderer::graph::Drawn;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::Frame;
use isard_layers::city::extrusion::{ExtrusionLayer, Roofs};
use isard_layers::feature_layers::circles::CircleLayer;
use isard_map::camera::{Camera, View};
use isard_rhi::memory::Group;
use isard_rhi::memory::{
    ArrayFormat, BlockFormat, BlockFormats, Buffer, BufferUse, Gpu, Image, ImageLevel, Object, Read, Released, Table,
    TableFormat, TargetFormat, table_size,
};
use std::cell::RefCell;
use std::fmt::Write;

/// The Earth's circumference at the equator (metres): Web Mercator's world
const WORLD_METRES: f64 = 40_075_016.686;
/// A block's side and the distance between two (metres)
const SIDE: f64 = 30.0;
const SPACING: f64 = 60.0;

/// A GPU's memory without a GPU: each object made a number, and what it is written down
#[derive(Default)]
pub(crate) struct Ledger {
    objects: RefCell<Vec<String>>,
    released: Released,
}

impl Ledger {
    /// The number of a new object, `what` it is
    fn note(&self, what: String) -> u32 {
        let mut objects = self.objects.borrow_mut();

        objects.push(what);
        objects.len() as u32
    }

    /// What object `id` is
    fn what(&self, id: u32) -> String {
        self.objects.borrow().get(id as usize - 1).cloned().unwrap_or_default()
    }
}

impl Gpu for Ledger {
    fn buffer(&self, usage: BufferUse, bytes: &[u8]) -> Buffer {
        let size = bytes.len() as u64;

        Buffer::new(
            self.note(format!("{usage:?} buffer, {}", crate::inspect::size(bytes.len()))),
            size,
            self.released.clone(),
        )
    }

    fn uniforms(&self, size: u64) -> Buffer {
        Buffer::new(self.note(format!("uniforms, {size} B")), size, self.released.clone())
    }

    fn write(&self, _buffer: &Buffer, _offset: u64, _bytes: &[u8]) {}

    fn table(&self, format: TableFormat, entries: usize) -> Result<Table, String> {
        let size = table_size(entries);

        Ok(Table::new(
            self.note(format!("{format:?} table, {} × {}", size.0, size.1)),
            format,
            size,
            self.released.clone(),
        ))
    }

    fn grid(&self, format: TableFormat, size: (u32, u32)) -> Result<Table, String> {
        Ok(Table::new(
            self.note(format!("{format:?} grid, {} × {}", size.0, size.1)),
            format,
            size,
            self.released.clone(),
        ))
    }

    fn write_rows(&self, _table: &Table, _row: u32, _bytes: &[u8]) {}

    fn atlas(&self, format: ArrayFormat, size: (u32, u32), layers: Option<u32>) -> Result<Image, String> {
        let layers = layers.map_or(String::new(), |l| format!(", {l} layers"));

        Ok(Image::new(
            self.note(format!("{format:?} atlas, {} × {}{layers}", size.0, size.1)),
            self.released.clone(),
        ))
    }

    fn write_region(&self, _atlas: &Image, _layer: u32, _origin: (u32, u32), _size: (u32, u32), _bytes: &[u8]) {}

    fn image(&self, _rgba: &[u8], size: (u32, u32), _mipmapped: bool) -> Result<Image, String> {
        Ok(Image::new(
            self.note(format!("RGBA image, {} × {}", size.0, size.1)),
            self.released.clone(),
        ))
    }

    fn compressed(&self, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<Image, String> {
        let size = levels.first().map_or((0, 0), |l| l.size);

        Ok(Image::new(
            self.note(format!("{format:?} image, {} × {}", size.0, size.1)),
            self.released.clone(),
        ))
    }

    fn block_formats(&self) -> BlockFormats {
        BlockFormats::default()
    }

    fn write_array(&self, _array: &Image, _layer: u32, _bytes: &[u8]) {}

    fn target(&self, format: TargetFormat, size: (u32, u32)) -> Result<Image, String> {
        Ok(Image::new(
            self.note(format!("{format:?} target, {} × {}", size.0, size.1)),
            self.released.clone(),
        ))
    }

    fn target_layers(&self, format: TargetFormat, size: (u32, u32), layers: u32, _: bool) -> Result<Image, String> {
        Ok(Image::new(
            self.note(format!("{format:?} target, {} × {}, {layers} layers", size.0, size.1)),
            self.released.clone(),
        ))
    }

    fn read(&self, _image: &Image, _region: (u32, u32, u32, u32)) -> Read {
        Read::new(self.note("read back".into()), self.released.clone())
    }

    fn read_buffer(&self, _buffer: &Buffer) -> Read {
        Read::new(self.note("read back".into()), self.released.clone())
    }

    fn take(&self, _read: &Read) -> Option<Result<Vec<u8>, String>> {
        None
    }

    fn release(&self) {
        self.released.borrow_mut().clear();
    }
}

/// Mercator units of a metre at the camera's latitude
fn unit(camera: &Camera) -> f64 {
    1.0 / (WORLD_METRES * lon_lat(camera.center).y.to_radians().cos())
}

/// The places of an `n` × `n` grid about the center (metres east and north)
fn places(n: usize) -> Vec<(f64, f64)> {
    let middle = (n as f64 - 1.0) / 2.0;

    (0..n * n)
        .map(|i| (((i % n) as f64 - middle) * SPACING, ((i / n) as f64 - middle) * SPACING))
        .collect()
}

/// An extrusion layer of an `n` × `n` grid of square blocks about the camera's center, rising towards its far corner,
/// added as the page adds them (`setExtrusionBatch`, `setFeatureStyle`)
fn blocks(gpu: &dyn Gpu, camera: &Camera, n: usize) -> Result<ExtrusionLayer, String> {
    let (center, unit) = (camera.center, unit(camera));
    let places = places(n);
    let points: Vec<DVec2> = places
        .iter()
        .flat_map(|&(east, north)| {
            let at = DVec2::new(center.x + east * unit, center.y - north * unit);
            let half = SIDE / 2.0 * unit;

            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)]
                .map(|(x, y)| at + DVec2::new(x, y) * half)
        })
        .collect();
    let count = places.len() as u32;
    let ring_start: Vec<u32> = (0..=count).map(|i| i * 5).collect();
    let polygon_start: Vec<u32> = (0..=count).collect();
    let feature: Vec<u32> = (0..count).collect();
    // A feature's style: its color, its second color, then its sizes by zoom (the third, a block's height)
    let style: Vec<f32> = (0..places.len())
        .flat_map(|i| {
            let mut floats = [0.0; FLOATS];
            let shade = 0.4 + 0.5 * i as f32 / places.len() as f32;

            floats[..4].copy_from_slice(&[shade, 0.55, 0.9 - shade / 2.0, 1.0]);
            floats[4..8].copy_from_slice(&[shade, 0.55, 0.9 - shade / 2.0, 1.0]);
            floats[12..16].fill(12.0 + 6.0 * i as f32);

            floats
        })
        .collect();
    let zeros = vec![0; places.len()];
    let heights = vec![0.0; places.len()];
    let mut layer = ExtrusionLayer::new(gpu);

    layer.set_batch(
        gpu,
        0,
        (
            &Polygons {
                points: &points,
                ring_start: &ring_start,
                polygon_start: &polygon_start,
            },
            &feature,
            places.len(),
        ),
        Roofs {
            shapes: &zeros,
            heights: &heights,
            metres: 1.0 / unit,
            ..Roofs::default()
        },
    )?;
    for features in layer.features(None) {
        features.set_style(gpu, &style);
    }

    Ok(layer)
}

/// A circle layer of a point between each block and the next, as the page adds them (`addCircles`)
fn circles(gpu: &dyn Gpu, camera: &Camera, n: usize) -> Result<CircleLayer, String> {
    let (center, unit) = (camera.center, unit(camera));
    let points: Vec<f64> = places(n)
        .into_iter()
        .flat_map(|(east, north)| {
            let (east, north) = (east + SPACING / 2.0, north);

            [center.x + east * unit, center.y - north * unit]
        })
        .collect();
    let count = points.len() / 2;
    let feature: Vec<u32> = (0..count as u32).collect();
    let style: Vec<f32> = (0..count)
        .flat_map(|_| {
            let mut floats = [0.0; FLOATS];

            floats[..4].copy_from_slice(&[0.9, 0.4, 0.2, 1.0]);
            floats[4..8].copy_from_slice(&[0.1, 0.1, 0.15, 1.0]);
            // Its radius and its stroke's width, CSS pixels
            floats[12..16].fill(6.0);
            floats[20..24].fill(1.5);

            floats
        })
        .collect();
    let mut layer = CircleLayer::new(gpu, (&points, &feature), count)?;

    layer.features.set_style(gpu, &style);

    Ok(layer)
}

/// A group of bindings: its uniforms and the objects of its slots, by their numbers
fn group(ledger: &Ledger, name: &str, g: &Group) -> String {
    let uniforms = g.uniforms.map_or("no uniforms".to_owned(), |b| {
        let offset = g.offset.map_or(String::new(), |o| format!(" at {o}"));

        format!("uniforms #{}{offset}", b.id())
    });
    let objects: Vec<String> = g
        .objects
        .iter()
        .flatten()
        .map(|o| match *o {
            Object::Buffer(id) | Object::Table(id) | Object::Image(id) | Object::Read(id) => {
                format!("#{id} {}", ledger.what(id))
            }
        })
        .collect();

    if objects.is_empty() {
        format!("{name}: {uniforms}")
    } else {
        format!("{name}: {uniforms}; {}", objects.join(", "))
    }
}

/// A draw's groups, those of the materials drawn here by name
fn bindings(ledger: &Ledger, b: &Bindings) -> Vec<String> {
    match b {
        Bindings::Blocks {
            overlay,
            features,
            batch,
        } => vec![
            group(ledger, "overlay", overlay),
            group(ledger, "features", features),
            group(ledger, "batch", batch),
        ],
        Bindings::Circles {
            overlay,
            features,
            circles,
        } => vec![
            group(ledger, "overlay", overlay),
            group(ledger, "features", features),
            group(ledger, "circles", circles),
        ],
        other => vec![format!("{other:?}")],
    }
}

/// The passes of a set, by name
fn passes(list: &DrawList) -> String {
    [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick, Pass::Offscreen]
        .into_iter()
        .filter(|&p| list.passes.has(p))
        .map(|p| format!("{p:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A layer's draw list, as a backend reads it
fn list(out: &mut String, ledger: &Ledger, (name, list, resources): (&str, &DrawList, &dyn Resources)) {
    let _ = writeln!(out, "{name}: {} draws, in the passes {}", list.count(), passes(list));

    for (i, draw) in list.draws().iter().enumerate() {
        let spans: Vec<String> = list
            .spans(draw)
            .iter()
            .map(|s| {
                if s.vertices == (0, 0) {
                    format!("indices {}..{}", s.first, s.end)
                } else {
                    format!(
                        "instances {}..{} of {} vertices",
                        s.first,
                        s.end,
                        s.vertices.1 - s.vertices.0
                    )
                }
            })
            .collect();

        let _ = writeln!(out, "  draw {i}: {:?}", draw.material);
        let _ = writeln!(out, "    spans: {}", spans.join(", "));
        if let Some(mesh) = resources.mesh(draw) {
            let buffers: Vec<String> = [
                ("vertices", mesh.vertices),
                ("indices", mesh.indices),
                ("instances", mesh.instances),
            ]
            .into_iter()
            .filter_map(|(what, b)| b.map(|b| format!("{what} #{} {}", b.id(), ledger.what(b.id()))))
            .collect();

            let _ = writeln!(out, "    mesh: {}", buffers.join(", "));
        }
        for group in resources
            .bindings(draw)
            .map(|b| bindings(ledger, &b))
            .unwrap_or_default()
        {
            let _ = writeln!(out, "    {group}");
        }
    }
}

/// The frame's passes, as the graph walks them: each one's view, target and parts
fn frame(out: &mut String, nodes: &[Drawn<View>], names: &[(&DrawList, &str)]) {
    let _ = writeln!(
        out,
        "frame (isard_graphic_engine::renderer::frame::walk over isard_graphic_engine::renderer::graph::FRAME): {} passes",
        nodes.len()
    );

    for (i, node) in nodes.iter().enumerate() {
        let target = node.target.as_ref().map_or("into the frame".to_owned(), |t| {
            let colors: Vec<String> = t.colors.iter().map(|c| format!("#{}", c.id())).collect();
            let depth = t.depth.map_or(String::new(), |d| format!(", depth #{}", d.id()));

            format!("into the target of colors {}{depth}", colors.join(", "))
        });
        let parts: Vec<String> = node
            .parts
            .iter()
            .map(|part| {
                let lists: Vec<&str> = part
                    .lists
                    .iter()
                    .map(|l| {
                        names
                            .iter()
                            .find(|(list, _)| std::ptr::eq(*list, l.list))
                            .map_or("a list", |(_, name)| name)
                    })
                    .collect();

                format!("\"{}\" ({:?} pass): {}", part.node, part.pass, lists.join(", "))
            })
            .collect();

        let _ = writeln!(
            out,
            "  {}. from the {} {target}",
            i + 1,
            if node.off_camera { "sun" } else { "camera" }
        );
        for part in parts {
            let _ = writeln!(out, "     {part}");
        }
    }
}

/// The report of `isard draws`
pub(crate) fn run(args: &Args) -> Result<String, String> {
    if let Some(extra) = args.positional.first() {
        return Err(format!("{extra}: takes no file"));
    }

    let n = args
        .option("--blocks")
        .map_or(Ok(3), str::parse::<usize>)
        .ok()
        .filter(|n| (1..=32).contains(n))
        .ok_or("--blocks: 1 to 32 a side")?;
    let camera = crate::tiles::camera(args, (17.0, 55.0))?;
    let view: View = camera.view();
    let ledger = Ledger::default();
    let mut extrusions = blocks(&ledger, &camera, n)?;
    let mut circles = circles(&ledger, &camera, n)?;
    let canvas = (camera.width as u32, camera.height as u32);
    let mut targets = Targets::default();

    // The camera's depth, as the labels behind the buildings and the effects ask for it
    targets.prepare(&ledger, canvas, (false, true, false))?;

    let frame_state = Frame {
        gpu: &ledger,
        camera: isard_map::camera::visible::layer_camera(&camera, &view),
        view: &view,
        sun: None,
        pixel_ratio: 1.0,
        relief: None,
        drape: None,
        night: 0.0,
        canvas,
        effect_ids: false,
        now: 0.0,
        float_targets: true,
        images: FrameImages::default(),
    };

    extrusions.prepare(&frame_state);
    circles.prepare(&frame_state);

    let center = lon_lat(camera.center);
    let mut out = format!(
        "{n} × {n} blocks and {} circles at {:.4}, {:.4}, zoom {:.1}, pitch {:.0}°, prepared for a frame of {} × {} \
         (isard_layers: ExtrusionLayer::prepare, CircleLayer::prepare)\n",
        n * n,
        center.x,
        center.y,
        camera.zoom,
        camera.pitch,
        canvas.0,
        canvas.1
    );

    list(
        &mut out,
        &ledger,
        ("extrusions", extrusions.list(), &extrusions as &dyn Resources),
    );
    list(
        &mut out,
        &ledger,
        ("circles", circles.list(), &circles as &dyn Resources),
    );

    let scene = Scene {
        view: &view,
        backdrop: None,
        layers: vec![
            (extrusions.list(), &extrusions as &dyn Resources).into(),
            (circles.list(), &circles as &dyn Resources).into(),
        ],
        copies: &[],
        ground: Vec::new(),
        shadows: None,
        analyses: SceneAnalyses::default(),
        depth_copy: None,
        images: isard_graphic_engine::renderer::frame::SceneImages::default(),
        clip: isard_graphic_engine::renderer::view::NO_CLIP,
    };
    let nodes = walk(&scene, &targets);

    frame(
        &mut out,
        &nodes,
        &[(extrusions.list(), "extrusions"), (circles.list(), "circles")],
    );

    let objects = ledger.objects.borrow();

    let _ = writeln!(
        out,
        "GPU memory (isard_rhi::memory::Gpu, a ledger here): {} objects",
        objects.len()
    );
    for (i, what) in objects.iter().enumerate() {
        let _ = writeln!(out, "  #{} {what}", i + 1);
    }

    Ok(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Args {
        Args::parse(words.iter().map(|w| (*w).to_owned())).unwrap()
    }

    #[test]
    fn the_blocks_and_circles_are_drawn_in_the_frame_and_the_camera_s_depth() {
        let report = run(&args(&[])).unwrap();

        assert!(
            report.contains("extrusions: 1 draws, in the passes Color, Depth, Lights, Pick"),
            "{report}"
        );
        assert!(
            report.contains("Blocks { translucent: false, source: Batches }"),
            "{report}"
        );
        assert!(
            report.contains("circles: 1 draws, in the passes Color, Pick"),
            "{report}"
        );
        assert!(report.contains("\"scene depth\" (Depth pass): extrusions"), "{report}");
        assert!(
            report.contains("\"frame\" (Color pass): extrusions, circles"),
            "{report}"
        );
    }

    #[test]
    fn a_ledger_numbers_its_objects() {
        let ledger = Ledger::default();
        let a = ledger.uniforms(48);
        let b = ledger.buffer(BufferUse::Vertices, &[0; 2048]);

        assert_eq!((a.id(), b.id()), (1, 2));
        assert_eq!(ledger.what(2), "Vertices buffer, 2.0 KB");
    }

    #[test]
    fn blocks_are_counted() {
        assert!(run(&args(&["--blocks", "0"])).is_err());
        assert_eq!(places(2).len(), 4);
    }
}
