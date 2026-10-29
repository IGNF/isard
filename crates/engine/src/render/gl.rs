//! Small WebGL2 helpers on top of glow

mod mesh;
mod objects;
mod shader;
mod state;
mod table;
mod upload;

pub use mesh::{Attribute, GRID, Grid, draw_instances};
pub(crate) use objects::uniform_struct;
pub use objects::{DepthTarget, Objects, program, sampler_units, uniforms};
pub use shader::{FULL_SCREEN_VERTEX, PROJECT, Projection, fragment_shader, vertex_shader};
pub use state::{DepthState, begin_lights, end_lights, lights_on_drawn, lights_over, reset_after_page, reset_state};
pub use table::{Table, table_rows, table_texture, upload_into};
#[cfg(feature = "tiles3d")]
pub use upload::image_bitmap_2d;
pub use upload::{area, bytes, context, mat4, region_fits, upload_bitmap_layer};

/// Width of the tables read with `texelFetch` (an entry per texel, row after row): 4096 is supported everywhere
/// WebGL2 is. GLSL: `table_texel(i)` (`COMMON`)
pub const TABLE_WIDTH: usize = 4096;
const _: () = assert!(TABLE_WIDTH.is_power_of_two());

/// Texels of the ramps (RGBA8, one row) that turn values into colors: the feature layers' and the networks'
pub const RAMP_TEXELS: usize = 256;

/// Texture units, set once per program (`sampler_units`). The raster pass takes 0 to `STACK - 1` for its tile pools and
/// `STACK` for the relief, the ground layers their own textures from `STACK + 1` up (`render::ground`); the layers
/// drawn over the ground share these
pub mod unit {
    /// A layer's own textures (a line layer's table, a network's values…); the sixth past the shared ones (WebGL2 has
    /// 16 units at least)
    pub const OWN: [u32; 6] = [1, 2, 3, 4, 5, 12];
    /// The drape: the page table and the elevation pool (`render::drape`)
    pub const PAGE: u32 = 6;
    /// The drape's elevation pool
    pub const HEIGHTS: u32 = 7;
    /// The feature textures (`render::features`)
    pub const STYLE: u32 = 8;
    /// The feature values (`render::features`)
    pub const VALUES: u32 = 9;
    /// The feature mask (hidden / selected bits, `render::features`)
    pub const MASK: u32 = 10;
    /// The feature ramps (`RAMP_TEXELS` wide)
    pub const RAMP: u32 = 11;
    /// The solid scene's depth seen from the camera (`Frame::scene_depth`)
    pub const SCENE_DEPTH: u32 = 13;
    /// The color drape: the page table of a raster layer draped on a 3D layer (`render::drape::COLOR`)
    #[cfg(feature = "tiles3d")]
    pub const COLOR_PAGE: u32 = 14;
    /// The color drape's tile pool
    #[cfg(feature = "tiles3d")]
    pub const COLORS: u32 = 15;
}
