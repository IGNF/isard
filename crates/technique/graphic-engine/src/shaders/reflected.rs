//! What the core's modules declare (`isard_rhi::reflect`), read by naga when the code was written: the web's engine
//! ships no naga. Written by `ISARD_UPDATE=1 cargo test -p isard-graphic-engine --test shaders`, checked by the same
//! test without the variable; not edited by hand.

use super::Shader;
use isard_rhi::reflect::{Binding, Dimension, Reflected, Sample, Sampling};

/// The bytes of the view's uniforms (`shared/view.wgsl`), group 0 binding 0 of every module reading the view
pub const VIEW_UNIFORMS: u64 = 432;

/// The bytes of a shader layer's own uniforms (its frame's, `layers/shader/isard.wgsl`), group 1 binding 0 of a custom
/// material's module
pub const LAYER_UNIFORMS: u64 = 96;

/// The engine's entry points in a custom material's module (its page's code names `vertex` and `fragment`), each with
/// the resources it reads (group, binding)
pub const LAYER_ENTRIES: &[(&str, &[(u32, u32)])] = &[("fragment_depth", &[])];

/// What `shader` declares; none for a module of a page's code (an effect, a ground or shader layer, a custom material)
#[must_use]
#[expect(clippy::too_many_lines, reason = "every module, one after the other")]
pub fn reflected(shader: &Shader) -> Option<Reflected> {
    Some(match shader {
        Shader::StencilClear => Reflected {
            resources: vec![],
            uses: vec![("vertex".to_owned(), vec![]), ("fragment".to_owned(), vec![])],
        },
        Shader::RasterCompose => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(96)),
                (
                    1,
                    6,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 1, Binding::Sampler(Sampling::Linear)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (
                    1,
                    3,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (
                    1,
                    5,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![false, false, false, false, false, false, false, false],
                ),
                (
                    "vertex".to_owned(),
                    vec![true, true, true, false, false, false, false, false],
                ),
                (
                    "fragment".to_owned(),
                    vec![false, true, false, true, true, true, true, true],
                ),
            ],
        },
        Shader::RasterMask => Reflected {
            resources: vec![],
            uses: vec![
                ("ring".to_owned(), vec![]),
                ("cover".to_owned(), vec![]),
                ("transparent".to_owned(), vec![]),
            ],
        },
        Shader::Globe => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(128)),
                (1, 0, Binding::Uniforms(16)),
                (
                    1,
                    1,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (1, 2, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![true, false, false, false]),
                ("fragment".to_owned(), vec![true, false, false, false]),
                ("vertex_cap".to_owned(), vec![true, false, false, false]),
                ("fragment_cap".to_owned(), vec![true, true, true, true]),
            ],
        },
        Shader::Space => Reflected {
            resources: vec![(0, 0, Binding::Uniforms(144))],
            uses: vec![
                ("screen".to_owned(), vec![false]),
                ("space_color".to_owned(), vec![true]),
            ],
        },
        Shader::Atmosphere { .. } => Reflected {
            resources: vec![(0, 0, Binding::Uniforms(112))],
            uses: vec![
                ("screen".to_owned(), vec![false]),
                ("atmosphere_color".to_owned(), vec![true]),
            ],
        },
        Shader::Lines => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (3, 0, Binding::Uniforms(32)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true, true,
                    ],
                ),
                (
                    "vertex_lifted".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true, true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        true, false,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, true,
                        false,
                    ],
                ),
                (
                    "vertex_parts".to_owned(),
                    vec![
                        false, true, true, true, false, false, false, false, false, false, false, false, false, false,
                        false,
                    ],
                ),
                (
                    "fragment_parts".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
            ],
        },
        Shader::Circles | Shader::VectorCircles => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (3, 0, Binding::Uniforms(16)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
            ],
        },
        Shader::Fills => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (1, 0, Binding::Uniforms(144)),
                (
                    1,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (1, 2, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (1, 4, Binding::Texture(Sample::Uint, Dimension::D2)),
                (1, 5, Binding::Texture(Sample::Uint, Dimension::D2)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, true, true, true, true, false, false, true, false, false,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "fragment_ids".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "vertex_screen".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "fragment_pixel_feature".to_owned(),
                    vec![
                        true, true, true, false, true, false, false, true, true, false, false, true, true,
                    ],
                ),
                (
                    "fragment_varied".to_owned(),
                    vec![
                        false, true, true, true, false, true, true, false, false, true, false, false, false,
                    ],
                ),
                (
                    "fragment_ids_varied".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, true, false, false, false,
                    ],
                ),
            ],
        },
        Shader::Volumes => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
            ],
        },
        Shader::Extrusions => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    3,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (3, 0, Binding::Uniforms(48)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true, true,
                        true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        true, true, false, false, true, true, true, false, false, false, false, false, false, false,
                        false, true,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_clip_depth".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "fragment_lights".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, true,
                    ],
                ),
            ],
        },
        Shader::VectorFills => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (3, 0, Binding::Uniforms(160)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    3,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    3,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, true, true, true, true, true, true, true, true,
                        false, false,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false, true,
                        true, true, true,
                    ],
                ),
                (
                    "fragment_ids".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
            ],
        },
        Shader::VectorLines => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (3, 0, Binding::Uniforms(64)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    6,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true, false,
                        true,
                    ],
                ),
                (
                    "vertex_lifted".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true, false,
                        true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        true, false, false,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, true,
                        false, false,
                    ],
                ),
                (
                    "vertex_parts".to_owned(),
                    vec![
                        false, true, true, true, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_parts".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "vertex_bent".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, true, false,
                        true,
                    ],
                ),
                (
                    "fragment_bent".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        true, true, false,
                    ],
                ),
                (
                    "fragment_pick_bent".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, true,
                        false, false,
                    ],
                ),
                (
                    "fragment_glow_bent".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        true, false, false,
                    ],
                ),
            ],
        },
        Shader::VectorBlocks => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (3, 0, Binding::Uniforms(48)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, true, false, true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        true, true, false, false, true, true, true, false, false, false, false, false, false, true,
                        true,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false,
                    ],
                ),
                (
                    "fragment_clip_depth".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_lights".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, true,
                    ],
                ),
            ],
        },
        Shader::VectorPixels => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 5, Binding::Sampler(Sampling::Linear)),
                (3, 0, Binding::Uniforms(48)),
                (3, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (3, 2, Binding::Texture(Sample::Uint, Dimension::D2)),
                (3, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, true,
                        false, false, false,
                    ],
                ),
                (
                    "fragment_mark".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false, false,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, true, true, true, true, true, true, true,
                        true, true, true,
                    ],
                ),
            ],
        },
        Shader::VectorGround => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(96)),
                (
                    1,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                ("fragment_depth".to_owned(), vec![false, false, false]),
                ("vertex".to_owned(), vec![false, false, false]),
                ("fragment".to_owned(), vec![true, true, true]),
            ],
        },
        Shader::Network => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(48)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (2, 2, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    5,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 6, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, false, false,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, true, false, false, false, false, true, true,
                    ],
                ),
                (
                    "fragment_halo".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, true, false, false, false, false, true, true,
                    ],
                ),
                (
                    "fragment_heat".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, true, false, false, false, false, true, true,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
            ],
        },
        Shader::Heat => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(32)),
                (0, 1, Binding::Sampler(Sampling::Linear)),
                (
                    0,
                    2,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![false, false, false]),
                ("fragment_blur".to_owned(), vec![true, false, true]),
                ("fragment_lay".to_owned(), vec![true, true, true]),
            ],
        },
        Shader::Flow => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(208)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![false, false, false, false, false, false, false, false, false],
                ),
                (
                    "vertex".to_owned(),
                    vec![true, true, true, true, false, false, false, true, true],
                ),
                (
                    "fragment".to_owned(),
                    vec![false, false, false, false, false, false, false, false, false],
                ),
            ],
        },
        Shader::Symbols => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(48)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    3,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    4,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    2,
                    5,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (
                    2,
                    6,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (2, 7, Binding::Sampler(Sampling::Linear)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, true, true, false, false, false, true, true, true, true, true, false, false, false,
                        true,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, true, false, false, false, false, true, true,
                        true, false,
                    ],
                ),
            ],
        },
        Shader::Scene => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(240)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (0, 2, Binding::Sampler(Sampling::Linear)),
                (0, 3, Binding::Texture(Sample::Depth, Dimension::D2)),
                (0, 4, Binding::Sampler(Sampling::Comparison)),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![false, false, false, false, false]),
                ("fragment".to_owned(), vec![true, true, false, true, true]),
            ],
        },
        Shader::ViewshedCompare => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(576)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    0,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
            ],
            uses: vec![
                ("vertex_screen".to_owned(), vec![false, false, false]),
                ("fragment_compare".to_owned(), vec![true, true, true]),
            ],
        },
        Shader::ViewshedTint => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(32)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                ("vertex_screen".to_owned(), vec![false, false]),
                ("fragment_tint".to_owned(), vec![true, true]),
                ("fragment_volume".to_owned(), vec![true, true]),
            ],
        },
        Shader::Outline => Reflected {
            resources: vec![(0, 0, Binding::Uniforms(96))],
            uses: vec![
                ("vertex_screen".to_owned(), vec![false]),
                ("vertex_outline".to_owned(), vec![true]),
                ("fragment_outline".to_owned(), vec![true]),
            ],
        },
        Shader::Quads => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(80)),
                (
                    1,
                    1,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (1, 2, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                ("fragment_depth".to_owned(), vec![false, false, false, false]),
                ("vertex_quad".to_owned(), vec![true, true, false, false]),
                ("fragment_quad".to_owned(), vec![false, true, true, true]),
            ],
        },
        Shader::Projectors => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(176)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    0,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    0,
                    3,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (0, 4, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                ("vertex_screen".to_owned(), vec![false, false, false, false, false]),
                ("fragment_project".to_owned(), vec![true, true, true, true, true]),
            ],
        },
        Shader::Panorama { .. } => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(1136)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    0,
                    2,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (0, 3, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![false, false, false, false]),
                ("fragment".to_owned(), vec![true, true, true, true]),
            ],
        },
        Shader::DepthCopy => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(16)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![false, false]),
                ("fragment".to_owned(), vec![true, true]),
            ],
        },
        Shader::Tiles3d { projected: true } => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(256)),
                (1, 1, Binding::Uniform),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (1, 3, Binding::Sampler(Sampling::Linear)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (2, 2, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (3, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (2, 7, Binding::Storage { read_only: true }),
                (2, 8, Binding::Storage { read_only: false }),
                (
                    3,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (2, 3, Binding::Uniform),
                (2, 4, Binding::Storage { read_only: false }),
                (2, 5, Binding::Storage { read_only: false }),
                (2, 6, Binding::Storage { read_only: false }),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![
                        true, true, false, false, false, true, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "vertex_plain".to_owned(),
                    vec![
                        true, true, false, false, false, true, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment".to_owned(),
                    vec![
                        true, true, true, true, true, true, true, true, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_lights".to_owned(),
                    vec![
                        true, true, true, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "vertex_point".to_owned(),
                    vec![
                        true, true, true, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_point".to_owned(),
                    vec![
                        false, true, true, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "vertex_projected".to_owned(),
                    vec![
                        false, false, true, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "fragment_splat".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false, false,
                    ],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_clip_depth".to_owned(),
                    vec![
                        true, true, false, false, false, false, false, false, false, false, false, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "project".to_owned(),
                    vec![
                        true, true, true, false, false, false, false, false, true, true, true, false, false, false,
                        false, false,
                    ],
                ),
                (
                    "fragment_splat_alone".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, true, false,
                        false, false, false,
                    ],
                ),
                (
                    "clear".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        true, false, false,
                    ],
                ),
                (
                    "count".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, true, false, false, false, true, true,
                        true, false,
                    ],
                ),
                (
                    "scan".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, false,
                        true, false, false,
                    ],
                ),
                (
                    "place".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false, false, true, true,
                        true, true,
                    ],
                ),
            ],
        },
        Shader::Tiles3d { projected: false } => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(256)),
                (1, 1, Binding::Uniform),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (1, 3, Binding::Sampler(Sampling::Linear)),
                (
                    2,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (2, 2, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (3, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![false, false, false, false, false, false, false, false, false],
                ),
                (
                    "vertex".to_owned(),
                    vec![true, true, false, false, false, true, false, false, false],
                ),
                (
                    "vertex_plain".to_owned(),
                    vec![true, true, false, false, false, true, false, false, false],
                ),
                (
                    "fragment".to_owned(),
                    vec![true, true, true, true, true, true, true, true, false],
                ),
                (
                    "fragment_lights".to_owned(),
                    vec![true, true, true, false, false, false, false, false, false],
                ),
                (
                    "vertex_point".to_owned(),
                    vec![true, true, true, false, false, false, false, false, false],
                ),
                (
                    "fragment_point".to_owned(),
                    vec![false, true, true, false, false, false, false, false, false],
                ),
                (
                    "vertex_projected".to_owned(),
                    vec![false, false, true, false, false, false, false, false, false],
                ),
                (
                    "fragment_splat".to_owned(),
                    vec![false, false, false, false, false, false, false, false, false],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![true, true, false, false, false, false, false, false, false],
                ),
                (
                    "fragment_clip_depth".to_owned(),
                    vec![true, true, false, false, false, false, false, false, false],
                ),
            ],
        },
        Shader::SplatsCompose | Shader::RasterReprojection => Reflected {
            resources: vec![(
                0,
                1,
                Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
            )],
            uses: vec![("vertex".to_owned(), vec![false]), ("fragment".to_owned(), vec![true])],
        },
        Shader::Models => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(128)),
                (1, 1, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
                ),
                (1, 3, Binding::Texture(Sample::Uint, Dimension::D2)),
                (
                    1,
                    4,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2Array),
                ),
                (1, 5, Binding::Sampler(Sampling::Linear)),
                (2, 0, Binding::Uniforms(64)),
                (2, 1, Binding::Sampler(Sampling::Linear)),
                (2, 2, Binding::Uniform),
                (
                    3,
                    1,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![
                        false, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "vertex".to_owned(),
                    vec![true, true, false, false, false, false, false, true, false, false, false],
                ),
                (
                    "vertex_plain".to_owned(),
                    vec![true, true, false, false, false, false, false, true, false, false, false],
                ),
                (
                    "vertex_skinned".to_owned(),
                    vec![true, true, false, false, false, false, false, true, false, true, false],
                ),
                (
                    "fragment".to_owned(),
                    vec![true, true, false, false, true, true, true, true, true, false, true],
                ),
                (
                    "fragment_pick".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "fragment_clip_depth".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, false, false, false, false,
                    ],
                ),
                (
                    "fragment_lights".to_owned(),
                    vec![
                        true, false, false, false, false, false, false, true, false, false, false,
                    ],
                ),
            ],
        },
        Shader::Points => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (1, 0, Binding::Uniforms(160)),
                (1, 1, Binding::Uniform),
                (
                    1,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    1,
                    3,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (1, 4, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                (
                    "fragment_depth".to_owned(),
                    vec![false, false, false, false, false, false],
                ),
                ("vertex".to_owned(), vec![true, true, true, true, true, true]),
                ("fragment".to_owned(), vec![false, false, true, false, false, false]),
                ("fragment_pick".to_owned(), vec![true, false, true, false, false, false]),
                (
                    "fragment_into_edl".to_owned(),
                    vec![false, false, true, false, false, false],
                ),
            ],
        },
        Shader::Edl => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(16)),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    0,
                    2,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                ("vertex_screen".to_owned(), vec![false, false, false]),
                ("fragment_edl".to_owned(), vec![true, true, true]),
            ],
        },
        Shader::Custom => Reflected {
            resources: vec![
                (
                    0,
                    0,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    0,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![false, false]),
                ("fragment_fill".to_owned(), vec![true, false]),
                ("fragment_over".to_owned(), vec![false, true]),
                ("fragment_canvas".to_owned(), vec![true, true]),
            ],
        },
        Shader::CustomPick => Reflected {
            resources: vec![
                (0, 0, Binding::Uniforms(432)),
                (
                    1,
                    0,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (
                    1,
                    1,
                    Binding::Texture(Sample::Float { filterable: false }, Dimension::D2),
                ),
                (1, 2, Binding::Texture(Sample::Depth, Dimension::D2)),
            ],
            uses: vec![
                ("fragment_depth".to_owned(), vec![false, false, false, false]),
                ("vertex".to_owned(), vec![false, false, false, false]),
                ("fragment_pick_over".to_owned(), vec![true, false, true, false]),
                ("fragment_pick_deep".to_owned(), vec![true, false, true, true]),
                ("fragment_pick_canvas".to_owned(), vec![true, true, true, false]),
            ],
        },
        Shader::XrEye => Reflected {
            resources: vec![
                (
                    0,
                    0,
                    Binding::Texture(Sample::Float { filterable: true }, Dimension::D2),
                ),
                (0, 1, Binding::Sampler(Sampling::Linear)),
            ],
            uses: vec![
                ("vertex".to_owned(), vec![false, false]),
                ("fragment".to_owned(), vec![true, true]),
                ("ray_vertex".to_owned(), vec![false, false]),
                ("ray_fragment".to_owned(), vec![false, false]),
            ],
        },
        Shader::Effect(_) | Shader::Ground { .. } | Shader::PageGeometry { .. } | Shader::Interned(_) => return None,
    })
}
