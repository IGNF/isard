//! Layers draped on the relief: where their vertices find the altitudes. The elevation tiles sit in the slots of a
//! texture array at various levels; a page table over the layer's extent (one texel per tile of a fixed level) gives
//! the slot and level of the deepest loaded tile at each place, so a vertex finds its altitude with two fetches and a
//! bilinear read, as the ground does. The table is rebuilt only when the pool changes.

use crate::render::gl::unit;
use crate::render::raster::RasterSource;
use geo::view::page::table;
use glam::DVec2;
use glow::HasContext;

/// A margin (Mercator) around the extent of a drape table (`Drape::update`): what lies on the very edge of a layer's
/// extent (a circle's center, a label's anchor, a building's corner) still falls in a cell of the table
pub const DRAPE_MARGIN: f64 = 1e-6;

/// GLSL: `altitude(merc)` in metres (0 off the table or before any tile), times `u_relief`
pub const ALTITUDE: &str = r"
uniform highp usampler2D u_page;
uniform highp sampler2DArray u_heights;
// First cell (x, y) and cells per world (2^level) of the table
uniform vec3 u_page_rect;
// Vertical exaggeration; 0: flat
uniform float u_relief;

float altitude(vec2 merc) {
  if (u_relief <= 0.0) return 0.0;
  ivec2 cell = ivec2(floor(merc * u_page_rect.z - u_page_rect.xy));
  ivec2 size = textureSize(u_page, 0);
  if (any(lessThan(cell, ivec2(0))) || any(greaterThanEqual(cell, size))) return 0.0;
  uvec4 entry = texelFetch(u_page, cell, 0);
  if (entry.b == 0u) return 0.0;
  // Position in the elevation tile, samples at the texel centers
  vec2 uv = fract(merc * exp2(float(entry.g)));
  vec2 p = clamp(uv * 256.0 - 0.5, 0.0, 255.0);
  ivec2 i = ivec2(floor(p));
  ivec2 j = min(i + 1, ivec2(255));
  vec2 f = p - vec2(i);
  int s = int(entry.r);
  float h00 = texelFetch(u_heights, ivec3(i.x, i.y, s), 0).r;
  float h10 = texelFetch(u_heights, ivec3(j.x, i.y, s), 0).r;
  float h01 = texelFetch(u_heights, ivec3(i.x, j.y, s), 0).r;
  float h11 = texelFetch(u_heights, ivec3(j.x, j.y, s), 0).r;
  return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y) * u_relief;
}
";

/// GLSL: `drape_color(at, table)`, the color of a raster layer draped on a 3D layer (straight alpha, its saturation
/// and opacity applied; transparent off the table or before any tile). `table`: the first cell of the tile's table
/// (tile x and y at its level) and its level (`Drape::table`); `at`: the position in cells from that first cell
/// (`Drape::cells`, worked out in f64 by the layer: Mercator in f32 is off by up to a metre at an ortho's depth). The
/// tile's texel found in integers (`tile_uv`), exact at any level
#[cfg(feature = "tiles3d")]
pub const COLOR: &str = r"
uniform highp usampler2D u_color_page;
uniform highp sampler2DArray u_colors;
// The raster layer's opacity (times the 3D layer's) and saturation
uniform vec2 u_color_style;

vec4 drape_color(vec2 at, uvec3 table) {
  ivec2 cell = ivec2(floor(at));
  ivec2 size = textureSize(u_color_page, 0);
  if (any(lessThan(cell, ivec2(0))) || any(greaterThanEqual(cell, size))) return vec4(0.0);
  uvec4 entry = texelFetch(u_color_page, cell, 0);
  if (entry.b == 0u) return vec4(0.0);
  // The cell within its tile, `entry.g` levels up: the low bits of its number
  uint shift = table.z - entry.g;
  uvec2 within = (table.xy + uvec2(cell)) & uvec2((1u << shift) - 1u);
  vec2 uv = (vec2(within) + fract(at)) / float(1u << shift);
  // Half a texel inside the tile: the next one in the pool is another place
  float half_texel = 0.5 / float(textureSize(u_colors, 0).x);
  vec4 c = texture(u_colors, vec3(clamp(uv, half_texel, 1.0 - half_texel), float(entry.r)));
  float grey = dot(c.rgb, vec3(0.299, 0.587, 0.114));
  return vec4(mix(vec3(grey), c.rgb, u_color_style.y), c.a * u_color_style.x);
}
";

/// Binds the pool of `source` for `COLOR` and sets its style (program in use), once for the tiles of a frame;
/// `opacity`: the 3D layer's, times the raster layer's
#[cfg(feature = "tiles3d")]
pub fn bind_colors(gl: &glow::Context, uniforms: &ColorUniforms, source: &RasterSource, opacity: f32) {
    // SAFETY: a uniform and a binding on the program in use (its sampler units set once, by `ColorUniforms::new`)
    unsafe {
        gl.uniform_2_f32(
            uniforms.style.as_ref(),
            opacity * source.options.opacity,
            source.options.saturation,
        );
        gl.active_texture(glow::TEXTURE0 + unit::COLORS);
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(source.pool()));
        gl.active_texture(glow::TEXTURE0);
    }
}

/// Where `at` (cells of a table from its first cell `first`, at `level`) falls in the tile of `tile_level` covering
/// it: the texture coordinates `COLOR` samples, rows from the north. The GLSL's reading, tested here
#[cfg(test)]
fn tile_uv(first: (u32, u32), level: u8, tile_level: u8, at: DVec2) -> DVec2 {
    let shift = level.saturating_sub(tile_level);
    let mask = (1u32 << shift) - 1;
    let cell = at.floor();
    let within = |first: u32, cell: f64| f64::from(first.wrapping_add(cell as u32) & mask);

    (DVec2::new(within(first.0, cell.x), within(first.1, cell.y)) + (at - cell)) / f64::from(1u32 << shift)
}

/// Page table of one layer
pub struct Drape {
    texture: Option<glow::Texture>,
    /// Pool generation the table was built from (0: never), and its extent
    generation: u64,
    extent: (DVec2, DVec2),
    /// First cell, size (cells) and level of the table
    first: (u32, u32),
    size: (u32, u32),
    level: u8,
}

impl Drape {
    /// No table yet: `bind` draws flat (relief 0) until an `update` builds one
    pub fn new() -> Self {
        Self {
            texture: None,
            generation: 0,
            extent: (DVec2::ZERO, DVec2::ZERO),
            first: (0, 0),
            size: (0, 0),
            level: 0,
        }
    }

    /// Rebuilds the table of the extent `min`..`max` if the pool changed there since (a tile in or out over it), or
    /// the extent changed. Not on every change of the pool: each elevation tile arriving anywhere rebuilt every draped
    /// layer's table (up to 512 × 512), frame after frame while the relief streamed in
    pub fn update(&mut self, gl: &glow::Context, min: DVec2, max: DVec2, source: &RasterSource) {
        if source.generation() == self.generation {
            return;
        }

        let same = self.texture.is_some() && self.generation != 0 && self.extent == (min, max);
        let elsewhere = same
            && source.changed_since(self.generation).is_some_and(|mut tiles| {
                tiles.all(|tile| {
                    let (a, b) = tile.bounds();

                    a.x > max.x || a.y > max.y || b.x < min.x || b.y < min.y
                })
            });

        self.generation = source.generation();
        if elsewhere {
            return;
        }
        self.extent = (min, max);

        let t = table(min, max, source.options.max_z, source.loaded());

        // Of the same size (its extent's): written over, not allocated again
        let again = self.texture.is_some() && t.size == self.size;

        self.first = t.first;
        self.size = t.size;
        self.level = t.level;

        // SAFETY: (re)allocation and upload of the table on the live context
        unsafe {
            let texture = match self.texture {
                Some(texture) => texture,
                None => match gl.create_texture() {
                    Ok(texture) => {
                        self.texture = Some(texture);

                        texture
                    }
                    Err(_) => return,
                },
            };

            gl.active_texture(glow::TEXTURE0 + unit::PAGE);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            if again {
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    t.size.0 as i32,
                    t.size.1 as i32,
                    glow::RGBA_INTEGER,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(t.cells.as_flattened())),
                );
            } else {
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8UI as i32,
                    t.size.0 as i32,
                    t.size.1 as i32,
                    0,
                    glow::RGBA_INTEGER,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(t.cells.as_flattened())),
                );
            }
            // Back to the default, which the other uploads expect
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Binds the table and the pool, sets the uniforms of `ALTITUDE` (program in use); `relief`: the source and its
    /// exaggeration, None for flat
    pub fn bind(&self, gl: &glow::Context, uniforms: &DrapeUniforms, relief: Option<(&RasterSource, f32)>) {
        let DrapeUniforms {
            page_rect: rect,
            relief: exaggeration,
            ..
        } = uniforms;
        let relief = relief.filter(|_| self.texture.is_some());

        // SAFETY: uniforms and bindings on the program in use (its sampler units set once, by `DrapeUniforms::new`)
        unsafe {
            gl.uniform_1_f32(exaggeration.as_ref(), relief.map_or(0.0, |(_, e)| e));

            let Some((source, _)) = relief else {
                return;
            };
            let n = f64::from(1u32 << self.level);

            gl.uniform_3_f32(rect.as_ref(), self.first.0 as f32, self.first.1 as f32, n as f32);
            gl.active_texture(glow::TEXTURE0 + unit::PAGE);
            gl.bind_texture(glow::TEXTURE_2D, self.texture);
            gl.active_texture(glow::TEXTURE0 + unit::HEIGHTS);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(source.pool()));
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Position in cells of the table from its first cell, of a Mercator point: `COLOR`'s `at`, in f64 (a layer adds
    /// its vertices' offsets in f32, small numbers)
    #[cfg(feature = "tiles3d")]
    #[must_use]
    pub fn cells(&self, m: DVec2) -> DVec2 {
        m * f64::from(1u32 << self.level) - DVec2::new(f64::from(self.first.0), f64::from(self.first.1))
    }

    /// The first cell (tile x and y at its level) and the level of the table, once an `update` built it: `COLOR`'s
    /// `table`
    #[cfg(feature = "tiles3d")]
    #[must_use]
    pub fn table(&self) -> Option<((u32, u32), u8)> {
        self.texture.map(|_| (self.first, self.level))
    }

    /// Binds the table for `COLOR` (its pool bound by `bind_colors`), `unit::COLOR_PAGE` the active unit: a layer
    /// drawing many tiles keeps it active from one to the next (a call a tile, not three)
    #[cfg(feature = "tiles3d")]
    pub fn bind_color_table(&self, gl: &glow::Context) {
        // SAFETY: a binding on the live context
        unsafe { gl.bind_texture(glow::TEXTURE_2D, self.texture) };
    }

    /// Deletes the page texture if made; the drape is not used afterwards
    pub fn delete(&self, gl: &glow::Context) {
        if let Some(texture) = self.texture {
            // SAFETY: texture owned by this table, not used afterwards
            unsafe { gl.delete_texture(texture) };
        }
    }
}

crate::render::gl::uniform_struct! {
    /// Uniform locations of `ALTITUDE` in a program
    pub struct DrapeUniforms {
        page: "u_page",
        heights: "u_heights",
        page_rect: "u_page_rect",
        relief: "u_relief",
    }
}

impl DrapeUniforms {
    /// Looks the uniforms up in `program` (one that includes `ALTITUDE`) and sets its two sampler units
    pub fn new(gl: &glow::Context, program: glow::Program) -> Self {
        let uniforms = Self::locate(gl, program);

        crate::render::gl::sampler_units(
            gl,
            program,
            &[
                (uniforms.page.as_ref(), unit::PAGE),
                (uniforms.heights.as_ref(), unit::HEIGHTS),
            ],
        );

        uniforms
    }
}

#[cfg(feature = "tiles3d")]
crate::render::gl::uniform_struct! {
    /// Uniform locations of `COLOR` in a program
    pub struct ColorUniforms {
        page: "u_color_page",
        colors: "u_colors",
        style: "u_color_style",
    }
}

#[cfg(feature = "tiles3d")]
impl ColorUniforms {
    /// Looks the uniforms up in `program` (one that includes `COLOR`) and sets its two sampler units
    pub fn new(gl: &glow::Context, program: glow::Program) -> Self {
        let uniforms = Self::locate(gl, program);

        crate::render::gl::sampler_units(
            gl,
            program,
            &[
                (uniforms.page.as_ref(), unit::COLOR_PAGE),
                (uniforms.colors.as_ref(), unit::COLORS),
            ],
        );

        uniforms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_of_the_tiles_own_level_is_the_whole_tile() {
        let uv = tile_uv((100, 200), 18, 18, DVec2::new(3.25, 4.75));

        assert_eq!(uv, DVec2::new(0.25, 0.75));
    }

    #[test]
    fn a_coarser_tile_is_read_where_the_cell_lies_in_it() {
        // Level 18, cell (101, 203) from first (100, 200) + (1, 3): in the level-16 tile (25, 50), at column 1 and
        // row 3 of its 4 × 4 cells
        let uv = tile_uv((100, 200), 18, 16, DVec2::new(1.5, 3.5));

        assert_eq!(uv, DVec2::new(1.5 / 4.0, 3.5 / 4.0));
    }

    #[test]
    fn a_first_cell_inside_a_coarse_tile_offsets_the_reading() {
        // First cell (102, 201) at level 18: the cell (0, 0) is column 2, row 1 of the level-16 tile
        let uv = tile_uv((102, 201), 18, 16, DVec2::new(0.0, 0.0));

        assert_eq!(uv, DVec2::new(0.5, 0.25));
    }

    #[test]
    fn cells_keep_a_millimetre_at_level_20_as_f32() {
        // Paris at level 20 (a cell some 38 m across at most): its cells from the table's first cell in f32 keep a
        // millimetre; the Mercator point itself in f32 rounds to 2^-25 of the world past 0.5, up to 1.2 m
        let m = DVec2::new(0.506_520_212_345_678, 0.344_048_765_432_101);
        let n = f64::from(1u32 << 20);
        let metres = |cells: f64| cells * 40_075_016.686 / n;
        let first = ((m.x * n) as u32 - 3, (m.y * n) as u32 - 5);
        let at = m * n - DVec2::new(f64::from(first.0), f64::from(first.1));

        assert!(metres((at.x - f64::from(at.x as f32)).abs()) < 1e-3);
        assert!(metres((at.y - f64::from(at.y as f32)).abs()) < 1e-3);
        assert!(metres(n * f64::from(f32::EPSILON) / 4.0) > 1.0);
    }
}
