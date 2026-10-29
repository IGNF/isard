//! The programs of a vector tiles layer, built once and shared by its tiles: the fills (their patterns, over the
//! relief the ground's depth), the lines (their joins and bends), the circles and the blocks (and their windows); the
//! patterns' atlas and zoom set on them

use super::LAYOUT;
use crate::layer::Frame;
use crate::render::extrusions::{self, BlockProgram};
use crate::render::features::circles::{self, CircleUniforms};
use crate::render::features::fills::{self, FillUniforms};
use crate::render::features::lines::{self, LineUniforms};
use crate::render::features::{FeatureUniforms, PATTERN, PATTERN_PLACE};
use crate::render::gl::{self, Objects, Projection, unit};
use crate::render::overlay::{LINE, Overlay};
use geo::view::camera::TILE_SIZE;
use glam::DVec2;
use glow::HasContext;

/// The fill program draws the features' patterns (`fills::VERTEX`)
pub(super) const PATTERNS: &str = "#define PATTERNS\n";
/// The patterns' texture unit (the icon atlas)
pub(super) const FILL_PATTERN_UNIT: u32 = unit::OWN[0];
/// The ground's depth under the patterns over the relief
pub(super) const GROUND_DEPTH_UNIT: u32 = unit::OWN[1];
/// The lines' patterns' texture unit (the icon atlas; the first is the line table's)
pub(super) const LINE_PATTERN_UNIT: u32 = unit::OWN[1];

/// The line program draws its pieces' joins and offset from their bends (`lines::VERTEX`)
pub(super) const BENDS: &str = "#define BENDS\n";

/// The fill program and its uniforms: those of a fill layer's, then the patterns' and the translation's
pub(super) struct FillProgram {
    pub(super) program: glow::Program,
    pub(super) uniforms: FillUniforms,
    pub(super) patterns: FillPatternUniforms,
    pub(super) projection: Projection,
    pub(super) features: FeatureUniforms,
}

/// The line program and its uniforms: those of a line layer's, then the joins', the translation's and the patterns'
pub(super) struct LineProgram {
    pub(super) overlay: Overlay,
    pub(super) uniforms: LineUniforms,
    pub(super) joins: LineJoinUniforms,
    pub(super) features: FeatureUniforms,
}

gl::uniform_struct! {
    /// The fill program's patterns, translation and ground under the relief
    pub(super) struct FillPatternUniforms {
        atlas: "u_atlas",
        atlas_size: "u_atlas_size",
        pattern_zoom: "u_pattern_zoom",
        pattern_center: "u_pattern_center",
        zoom_fraction: "u_zoom_fraction",
        translate: "u_translate",
        ground: "u_ground",
        ground_depth: "u_ground_depth",
        inverse: "u_inverse",
        screen: "u_screen",
        world_size: "u_world_size",
    }
}

gl::uniform_struct! {
    /// The line program's joins, translation and patterns
    pub(super) struct LineJoinUniforms {
        join: "u_join",
        miter_limit: "u_miter_limit",
        translate: "u_translate",
        atlas: "u_atlas",
        atlas_size: "u_atlas_size",
    }
}

/// Binds the icon atlas (the patterns' images) to `unit` and sets its size on the program in use (none: 0, 0, no
/// pattern drawn)
pub(super) fn bind_atlas(frame: &Frame, unit: u32, size_uniform: Option<&glow::UniformLocation>) {
    let (atlas, size) = frame.icons.map_or((None, (0, 0)), |(t, s)| (Some(t), s));
    let gl = frame.gl;

    // SAFETY: a binding and a uniform on the program in use, the atlas owned by the engine
    unsafe {
        gl.active_texture(glow::TEXTURE0 + unit);
        gl.bind_texture(glow::TEXTURE_2D, atlas);
        gl.active_texture(glow::TEXTURE0);
        gl.uniform_2_f32(size_uniform, size.0 as f32, size.1 as f32);
    }
}

/// Sets the whole zoom under the camera's and the fraction past it on the program in use (the patterns fade from one's
/// to the next's); the whole zoom
pub(super) fn set_pattern_zoom(
    frame: &Frame,
    whole_uniform: Option<&glow::UniformLocation>,
    fraction_uniform: Option<&glow::UniformLocation>,
) -> f64 {
    let zoom = frame.camera.zoom;
    let whole = zoom.floor();

    // SAFETY: uniforms on the program in use
    unsafe {
        frame.gl.uniform_1_f32(whole_uniform, whole as f32);
        frame.gl.uniform_1_f32(fraction_uniform, (zoom - whole) as f32);
    }

    whole
}

/// The circle program and its uniforms
pub(super) struct CircleProgram {
    pub(super) overlay: Overlay,
    pub(super) uniforms: CircleUniforms,
    pub(super) features: FeatureUniforms,
}

/// A point (Mercator) in CSS pixels of the world at the `whole` zoom and at the next, worked out in f64 (modulo 65536:
/// exact in the shader; `features::PATTERN_PLACE`)
pub(super) fn pattern_origin(m: DVec2, whole: f64) -> [f32; 4] {
    let at = |zoom: f64| (m * TILE_SIZE * 2f64.powf(zoom)) % 65536.0;
    let (a, b) = (at(whole), at(whole + 1.0));

    [a.x as f32, a.y as f32, b.x as f32, b.y as f32]
}

/// The programs of a layer
pub(super) struct Programs {
    pub(super) fill: FillProgram,
    pub(super) line: LineProgram,
    pub(super) block: BlockProgram,
    /// The blocks' lit windows at night
    pub(super) windows: BlockProgram,
    pub(super) circle: CircleProgram,
}

impl Programs {
    /// Builds the programs and sets their samplers' units
    pub(super) fn new(gl: &glow::Context) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let layout = crate::render::features::glsl(LAYOUT);
        let fill_program = objects.program(
            &gl::vertex_shader(&[gl::PROJECT, &layout, PATTERNS, PATTERN_PLACE, fills::VERTEX]),
            &gl::fragment_shader(&[PATTERNS, PATTERN, PATTERN_PLACE, fills::FRAGMENT]),
        )?;
        let overlay = Overlay::new(
            &mut objects,
            gl,
            &[LINE, &layout, BENDS, lines::VERTEX],
            &[BENDS, lines::FRAGMENT],
        )?;
        let line_program = overlay.program;
        let circle_overlay = Overlay::new(&mut objects, gl, &[&layout, circles::VERTEX], &[circles::FRAGMENT])?;
        let circle_program = circle_overlay.program;
        // The blocks with their patterns (`fill-extrusion-pattern`), the windows over them
        let patterned = format!("{PATTERNS}{layout}{PATTERN_PLACE}");
        let block_fragment = format!("{PATTERNS}{PATTERN}{}", extrusions::FRAGMENT);
        let block = BlockProgram::new(&mut objects, gl, &patterned, &block_fragment)?;
        let windows = BlockProgram::new(&mut objects, gl, &patterned, extrusions::WINDOWS)?;

        objects.keep();

        let line_uniforms = LineUniforms::locate(gl, line_program);
        let joins = LineJoinUniforms::locate(gl, line_program);

        gl::sampler_units(
            gl,
            line_program,
            &[
                (line_uniforms.lines.as_ref(), lines::LINES_UNIT),
                (joins.atlas.as_ref(), LINE_PATTERN_UNIT),
            ],
        );

        let patterns = FillPatternUniforms::locate(gl, fill_program);

        gl::sampler_units(
            gl,
            fill_program,
            &[
                (patterns.atlas.as_ref(), FILL_PATTERN_UNIT),
                (patterns.ground_depth.as_ref(), GROUND_DEPTH_UNIT),
            ],
        );

        Ok(Self {
            fill: FillProgram {
                program: fill_program,
                uniforms: FillUniforms::locate(gl, fill_program),
                patterns,
                projection: Projection::new(gl, fill_program),
                features: FeatureUniforms::new(gl, fill_program),
            },
            line: LineProgram {
                overlay,
                uniforms: line_uniforms,
                joins,
                features: FeatureUniforms::new(gl, line_program),
            },
            block,
            windows,
            circle: CircleProgram {
                overlay: circle_overlay,
                uniforms: CircleUniforms::locate(gl, circle_program),
                features: FeatureUniforms::new(gl, circle_program),
            },
        })
    }
}
