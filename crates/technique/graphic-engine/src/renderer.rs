//! What the renderer draws and how, without a GPU of its own: it describes, the backends of `isard-rhi` draw, driven by
//! one renderer of the walked nodes (`frame::nodes`). A module a subject:
//!
//! The frame:
//! - `graph`: its passes, what each reads and writes;
//! - `frame`: the graph walked into its targets, its nodes drawn (`frame::nodes`);
//! - `draw`: a layer's draw list: each draw's material, mesh, bindings and spans, by handle of the GPU's memory;
//! - `pipelines`: the materials' and the kernels' pipelines, kept from one frame to the next;
//! - `stencil`: the stencil the lists of a pass share;
//! - `material`: each material by its interface: its vertices, its steps in each pass, its module;
//! - `custom`: the materials an application describes at run time;
//! - `compute`: the kernels' dispatches;
//! - `view`: the view's uniforms;
//! - `refusal`: the targets the GPU refused to make;
//! - `immersive`: an immersive session's eyes laid into its layer.
//!
//! Behind, under and over the layers:
//! - `backdrop`: the sky, the space, the globe behind and under the tiles;
//! - `ground`: the relief's tiles, one grid drawn at many instances;
//! - `ground_pages`: what lies on the ground composed into a page a tile;
//! - `pages`: a tiled source's tiles in a texture array, and their page table;
//! - `polar_caps`: a raster layer's images at the poles;
//! - `shadows`: the sun's shadows, the night;
//! - `effects`: the page's effects over the frame;
//! - `depth_copy`: the camera's depth copied small and read back;
//! - `picking`: what is under a screen point.
//!
//! The layers' draws:
//! - `overlay`: what the layers drawn over the ground share: their anchor, their page tables;
//! - `feature_tables`: each feature's style, value and visibility;
//! - `tiles`: a vector tile's buffers, a vector layer's list;
//! - `glyph_atlas`: the labels' glyphs and icons, packed as their bitmaps arrive;
//! - `collisions`: the labels' placement;
//! - `flow`: the trails of a flow's particles;
//! - `points`: a point cloud's points;
//! - `edl`: the Eye-Dome Lighting a layer asks for;
//! - `meshes`: a decoded mesh's buffers;
//! - `images`: its images;
//! - `models`: a model drawn at many instances;
//! - `tiles3d`: a 3D Tiles layer's tiles;
//! - `fades`: their changes of level;
//! - `splats`: Gaussian splats, sorted and projected;
//! - `projections`: a panorama, a projector, an image in the scene;
//! - `outlines`: segments drawn in space over the frame;
//! - `viewshed`: what observers see, tinted over the frame.
//!
//! And here, the styles of a vector tile's features packed into the texels its shaders read
//! (`shaders/layers/vectors/*.wgsl`, `FEATURE_TEXELS` a feature). Technique level: see `docs/contribute/decisions.md`.

pub mod backdrop;
pub mod collisions;
pub mod compute;
pub mod custom;
pub mod depth_copy;
pub mod draw;
pub mod edl;
pub mod effects;
pub mod fades;
pub mod feature_tables;
pub mod flow;
pub mod frame;
pub mod glyph_atlas;
pub mod graph;
pub mod ground;
pub mod ground_pages;
pub mod images;
pub mod immersive;
pub mod material;
pub mod meshes;
pub mod models;
pub mod outlines;
pub mod overlay;
pub mod pages;
pub mod picking;
pub mod pipelines;
pub mod points;
pub mod polar_caps;
pub mod projections;
pub mod refusal;
pub mod shadows;
pub mod splats;
pub mod stencil;
pub mod tiles;
pub mod tiles3d;
pub mod view;
pub mod viewshed;
#[cfg(test)]
pub(crate) mod written_pass;

use isard_data::style::{EncodedStyles, FeatureStyle, Primitive, TileStyles};

/// Texels per feature of a vector tile, four floats each, in this order:
///
/// 0. its color (a circle's: its fill's);
/// 1. the tile's four zooms, those of its first values;
/// 2. its first values (a line's width, a circle's radius, a building's height); a fill's pattern's place in the icon
///    atlas instead (x, y, width, height in texels);
/// 3. the tile's zooms again, those of its second values (a line's outline has none: a fill's pattern's pixel ratio in
///    x for a fill);
/// 4. its second values (a line's offset, a circle's stroke width, a building's base);
/// 5. its zoom range (x included to y excluded, every zoom when y is not past x), a line's blur (CSS pixels), a
///    circle's (a share of the circle with its stroke) or 1 for a landmark building in z, a line's or a building's
///    pattern's pixel ratio in w (0: none);
/// 6. its second color (its color at the end of the tile's zooms, a circle's stroke's); a line's or a building's
///    pattern's place in the icon atlas instead.
pub const FEATURE_TEXELS: usize = 7;

/// Where a pattern's image is in the icon atlas, as the page placed it: x, y, width, height (texels), and its pixels
/// per CSS pixel; all zeros for an image the atlas does not have (the feature drawn without it)
pub type PatternPlace = [f32; 5];

/// The texels of a tile's features (`FEATURE_TEXELS` each), their patterns at `places` (by their index in the tile's
/// names)
#[must_use]
pub fn feature_texels(styles: &TileStyles, places: &[PatternPlace]) -> Vec<[f32; 4]> {
    let mut texels = Vec::with_capacity(styles.features.len() * FEATURE_TEXELS);

    for feature in &styles.features {
        texels.extend(texels_of(feature, styles.zooms, places));
    }

    texels
}

/// The texels of a tile's features from their styles as the vector tiles module wrote them
/// (`TileStyles::to_floats`), read and packed one by one; None if the floats are not styles
#[must_use]
pub fn feature_texels_of_floats(floats: &[f32], places: &[PatternPlace]) -> Option<Vec<[f32; 4]>> {
    let styles = EncodedStyles::of(floats)?;
    let mut texels = vec![[0.0; 4]; styles.len() * FEATURE_TEXELS];

    for (out, feature) in texels
        .as_chunks_mut::<FEATURE_TEXELS>()
        .0
        .iter_mut()
        .zip(styles.features())
    {
        *out = texels_of(&feature?, styles.zooms, places);
    }

    Some(texels)
}

#[expect(
    clippy::inline_always,
    reason = "inlined into the loop over a tile's features: 15 % faster in wasm on PLAN IGN z14"
)]
#[inline(always)]
fn texels_of(feature: &FeatureStyle, zooms: [f32; 4], places: &[PatternPlace]) -> [[f32; 4]; FEATURE_TEXELS] {
    let place_of = |pattern: Option<u32>| pattern.map(|p| places.get(p as usize).copied().unwrap_or_default());
    let [from, to] = feature.zoom_range;

    match feature.primitive {
        Primitive::Fill(f) => {
            let (place, ratio) = place_of(f.pattern).map_or(([0.0; 4], 0.0), split);

            [
                f.color,
                zooms,
                place,
                [ratio, 0.0, 0.0, 0.0],
                [0.0; 4],
                [from, to, 0.0, 0.0],
                f.end_color,
            ]
        }
        Primitive::Line(l) => {
            let (second, ratio) = place_of(l.pattern).map_or((l.end_color, 0.0), split);

            [
                l.color,
                zooms,
                l.width,
                zooms,
                l.offset,
                [from, to, l.blur, ratio],
                second,
            ]
        }
        Primitive::Circle(c) => [
            c.color,
            zooms,
            c.radius,
            zooms,
            c.stroke_width,
            [from, to, c.blur, 0.0],
            c.stroke_color,
        ],
        Primitive::Extrusion(e) => {
            let (second, ratio) = place_of(e.pattern).map_or((e.end_color, 0.0), split);
            let landmark = f32::from(u8::from(e.landmark));

            [
                e.color,
                zooms,
                e.height,
                zooms,
                e.base,
                [from, to, landmark, ratio],
                second,
            ]
        }
    }
}

/// A pattern's place and its pixel ratio
fn split([x, y, width, height, ratio]: PatternPlace) -> ([f32; 4], f32) {
    ([x, y, width, height], ratio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_data::style::{Fill, Line};

    #[test]
    fn a_line_s_pattern_takes_its_second_color_s_texel_a_fill_s_its_first_values() {
        let line = Line {
            color: [1.0, 0.0, 0.0, 1.0],
            end_color: [0.0, 1.0, 0.0, 1.0],
            width: [1.0, 2.0, 3.0, 4.0],
            offset: [0.0, -1.0, -2.0, -3.0],
            blur: 0.5,
            pattern: None,
        };
        let styles = TileStyles {
            zooms: [13.5, 14.0, 17.0, 20.0],
            features: vec![
                FeatureStyle {
                    zoom_range: [12.0, 99.0],
                    primitive: Primitive::Line(line),
                },
                FeatureStyle {
                    zoom_range: [0.0, 0.0],
                    primitive: Primitive::Line(Line {
                        pattern: Some(1),
                        ..line
                    }),
                },
                FeatureStyle {
                    zoom_range: [0.0, 0.0],
                    primitive: Primitive::Fill(Fill {
                        color: [0.0, 0.0, 1.0, 1.0],
                        end_color: [0.0, 0.0, 1.0, 1.0],
                        pattern: Some(0),
                    }),
                },
            ],
            patterns: vec!["dots".to_owned(), "hatch".to_owned()],
        };
        let texels = feature_texels(&styles, &[[1.0, 2.0, 3.0, 4.0, 2.0], [5.0, 6.0, 7.0, 8.0, 1.0]]);

        assert_eq!(texels.len(), 3 * FEATURE_TEXELS);
        assert_eq!(
            &texels[..FEATURE_TEXELS],
            &[
                [1.0, 0.0, 0.0, 1.0],
                styles.zooms,
                [1.0, 2.0, 3.0, 4.0],
                styles.zooms,
                [0.0, -1.0, -2.0, -3.0],
                [12.0, 99.0, 0.5, 0.0],
                [0.0, 1.0, 0.0, 1.0],
            ]
        );
        // The line's pattern in place of its second color, its pixel ratio after its blur
        assert_eq!(texels[FEATURE_TEXELS + 6], [5.0, 6.0, 7.0, 8.0]);
        assert_eq!(texels[FEATURE_TEXELS + 5], [0.0, 0.0, 0.5, 1.0]);
        // The fill's in place of its first values, its pixel ratio in the next texel
        assert_eq!(texels[2 * FEATURE_TEXELS + 2], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(texels[2 * FEATURE_TEXELS + 3], [2.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_floats_of_styles_are_packed_as_the_styles_are() {
        let styles = TileStyles {
            zooms: [1.0, 2.0, 3.0, 4.0],
            features: vec![FeatureStyle {
                zoom_range: [5.0, 99.0],
                primitive: Primitive::Fill(Fill {
                    color: [1.0, 0.0, 0.0, 1.0],
                    end_color: [0.0, 1.0, 0.0, 1.0],
                    pattern: Some(0),
                }),
            }],
            patterns: vec!["dots".to_owned()],
        };
        let places = [[1.0, 2.0, 3.0, 4.0, 2.0]];

        assert_eq!(
            feature_texels_of_floats(&styles.to_floats(), &places),
            Some(feature_texels(&styles, &places))
        );
        assert_eq!(feature_texels_of_floats(&[0.0; 5], &places), None);
    }

    #[test]
    fn a_pattern_the_atlas_does_not_have_is_drawn_as_nothing() {
        let styles = TileStyles {
            zooms: [0.0; 4],
            features: vec![FeatureStyle {
                zoom_range: [0.0, 0.0],
                primitive: Primitive::Fill(Fill {
                    color: [1.0; 4],
                    end_color: [1.0; 4],
                    pattern: Some(3),
                }),
            }],
            patterns: Vec::new(),
        };

        assert_eq!(feature_texels(&styles, &[])[2..4], [[0.0; 4], [0.0; 4]]);
    }
}
