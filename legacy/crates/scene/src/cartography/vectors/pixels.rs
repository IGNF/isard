//! A vector layer's fills of colors of their own over the relief: each pixel's color found off the frame, before the
//! frame's pass, as `Material::Fills { varied }` does for a fill layer. The ground point under each pixel is written
//! first over the screen (`Material::VectorGround`, from the relief's ground from the camera), its depth with it; then
//! for each such sublayer, into its layer of the pixels' colors, each tile's box (its prisms') marks in the stencil the
//! pixels whose ground point it holds, its faces in front of the ground, and colors them, its faces turned away behind
//! it (`Material::VectorPixels`): only the tile holding a pixel's ground point works there. The box holding the eye
//! marks none and colors every pixel it covers. The frame's fills then read their pixel's color.

use super::tile::Tile;
use crate::Frame;
use isard_graphic_engine::renderer::draw::{DrawList, Material, Pass, Passes, Span};
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::material::PixelPart;
use isard_rhi::encode::DepthOps;
use isard_rhi::memory::{Buffer, Gpu, Image, Object, TargetFormat};
use isard_rhi::memory::{Group, Handle};

/// The uniforms of the pass of the ground points (`vectors/ground.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PointUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    inverse: [f32; 16],
    screen: [f32; 4],
}

/// Layers of the pixels' colors at least: a texture of one layer is viewed as a plain 2D texture, which the shader's
/// array then never reads
const MIN_LAYERS: u32 = 2;

/// Its pixels' colors over the relief at the canvas's size (`TargetFormat::Colors`, a layer a sublayer), the ground
/// point under each pixel (`TargetFormat::GroundPoints`), the depth and stencil its passes share, the ground points'
/// uniforms; its lists off the frame: the ground points, then a sublayer's boxes each
pub struct ReliefPixels {
    size: (u32, u32),
    layers: u32,
    colors: Image,
    points: Image,
    depth: Image,
    uniforms: Buffer,
    ground: DrawList,
    sublayers: Vec<DrawList>,
    /// The relief's ground from the camera the ground points are read from
    ground_depth: Option<Object>,
}

/// The handle of the draw of the ground points: no tile's
const GROUND: Handle = Handle(u32::MAX);

impl ReliefPixels {
    /// Its images for the canvas and `layers` sublayers at least, made again from `kept` when either outgrew it
    fn of(gpu: &dyn Gpu, kept: Option<Self>, (size, layers): ((u32, u32), u32)) -> Option<Self> {
        if let Some(kept) = kept.filter(|k| k.size == size && k.layers >= layers) {
            return Some(kept);
        }

        let layers = layers.max(MIN_LAYERS);

        Some(Self {
            size,
            layers,
            colors: gpu.target_layers(TargetFormat::Colors, size, layers, false).ok()?,
            points: gpu.target(TargetFormat::GroundPoints, size).ok()?,
            depth: gpu.target(TargetFormat::Depth, size).ok()?,
            uniforms: gpu.uniforms(size_of::<PointUniforms>() as u64),
            ground: DrawList::default(),
            sublayers: Vec::new(),
            ground_depth: None,
        })
    }

    /// The image of the pixels' colors the fills read
    #[must_use]
    pub fn colors(&self) -> Object {
        self.colors.object()
    }

    /// The ground points' image the boxes read
    #[must_use]
    pub fn points(&self) -> Object {
        self.points.object()
    }

    /// Its lists off the frame, in order: the ground points, then each sublayer's boxes
    pub fn stages(&self) -> impl Iterator<Item = &DrawList> {
        std::iter::once(&self.ground).chain(&self.sublayers)
    }

    /// The target of `list`, one of its stages: the ground points, the depth cleared and kept; a sublayer's layer of
    /// the pixels' colors, the depth loaded (its stencil cleared, marked again)
    #[must_use]
    pub fn target(&self, list: &DrawList) -> Option<Target<'_>> {
        if std::ptr::eq(list, &raw const self.ground) {
            return Some(Target {
                colors: vec![&self.points],
                depth: Some(&self.depth),
                layer: 0,
                load_colors: false,
                keep_colors: true,
                depth_ops: DepthOps {
                    load: false,
                    keep: true,
                },
                mips: &[],
            });
        }

        let layer = self.sublayers.iter().position(|own| std::ptr::eq(list, own))?;

        Some(Target {
            colors: vec![&self.colors],
            depth: Some(&self.depth),
            layer: layer as u32,
            load_colors: false,
            keep_colors: true,
            depth_ops: DepthOps { load: true, keep: true },
            mips: &[],
        })
    }

    /// The group of the ground points' draw: its uniforms, the relief's ground from the camera
    #[must_use]
    pub fn points_group(&self) -> Option<Group<'_>> {
        Some(Group::new(&self.uniforms, &[Some(self.ground_depth?)]))
    }

    /// Whether `handle` is the ground points' draw's
    #[must_use]
    pub fn is_ground(handle: Handle) -> bool {
        handle == GROUND
    }
}

/// The relief pixels of the frame: their images for the canvas and the `varied` sublayers, the ground points'
/// uniforms, the lists of the ground points and of each sublayer's boxes over the tiles shown (`eye_tiles` coloring
/// without a mark); none without the relief's ground or such a sublayer
pub(super) fn prepare<'a>(
    frame: &Frame,
    kept: Option<ReliefPixels>,
    (tiles, varied, eye_tiles): (impl Iterator<Item = (u32, &'a Tile)> + Clone, &[usize], &[u32]),
) -> Option<ReliefPixels> {
    let ground_depth = frame.images.ground_depth.filter(|_| !varied.is_empty())?;
    let mut pixels = ReliefPixels::of(frame.gpu, kept, (frame.canvas, varied.len() as u32))?;
    let camera = frame.camera;
    let ((xh, xl), (yh, yl)) = (
        isard_graphic_engine::scene::split(camera.center.x),
        isard_graphic_engine::scene::split(camera.center.y),
    );

    frame.gpu.write(
        &pixels.uniforms,
        0,
        bytemuck::bytes_of(&PointUniforms {
            center_hi: [xh, yh],
            center_lo: [xl, yl],
            inverse: isard_graphic_engine::renderer::view::matrix(&frame.view.inverse),
            screen: [frame.canvas.0 as f32, frame.canvas.1 as f32, 0.0, 0.0],
        }),
    );
    pixels.ground_depth = Some(ground_depth);

    let off_frame = Passes::NONE.with(Pass::Offscreen);
    let screen = [Span::instances((0, 1), (0, 3))];
    let a_box = [Span::instances((0, 1), (0, 36))];

    pixels.ground.clear(off_frame);
    pixels
        .ground
        .push_spans(Material::VectorGround, (GROUND, GROUND), screen);
    pixels.sublayers.resize_with(varied.len(), DrawList::default);
    for (list, &s) in pixels.sublayers.iter_mut().zip(varied) {
        list.clear(off_frame);
        for (n, (key, tile)) in tiles.clone().filter(|(_, t)| t.shown.0).enumerate() {
            let handle = Handle(key);

            if !tile.relief_fills.get(s).is_some_and(Option::is_some) {
                continue;
            }

            let handles = (handle, Handle(s as u32));
            let part = |part| Material::VectorPixels { part };

            // Its box's faces in front of the ground mark its pixels with its number, its faces behind them draw there
            if eye_tiles.contains(&key) {
                list.push_spans(part(PixelPart::Inside), handles, a_box);
            } else {
                list.set_reference((n % 255 + 1) as u8);
                list.push_spans(part(PixelPart::Mark), handles, a_box);
                list.push_spans(part(PixelPart::Color), handles, a_box);
            }
        }
    }

    Some(pixels)
}
