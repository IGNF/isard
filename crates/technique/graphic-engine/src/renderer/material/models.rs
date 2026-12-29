//! Technique · materials: the vertices and steps of the placed models. It does not know the formats they come from.

use crate::renderer::draw::Pass;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// Which vertex buffers a model has besides its vertices and instances (`Material::Models`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelVertices {
    /// None
    Plain,
    /// The features of its vertices
    Featured,
    /// The skin of its vertices, which holds their feature, for a model with animations
    Skinned,
}

/// Which part of a model's draws a draw is (`Material::Models`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelPart {
    /// What the camera can show, in the frame
    Seen,
    /// The same, for its glow at night
    Lit,
    /// In the picking pass, those the camera shows, each drawn as its index
    Picked,
    /// What the camera or the sun can show, in a scene's depth
    Shadow,
}

/// The attributes of a model's vertex (`meshes::vertices`), its position then its texture coordinates
const MODEL_VERTEX: [Attribute; 2] = [
    Attribute {
        location: 0,
        format: Format::Float32x3,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 12,
    },
];

/// The bytes of a model's instance, which are the `models::INSTANCE_FLOATS` floats written by `models::pack_instance`
pub const MODEL_INSTANCE_BYTES: u32 = 88;

/// The attributes of a model's instance, in order its offset and altitude, the three columns of its model matrix, the
/// low part of its offset, the cosine and sine of its latitude and longitude, and its index among the layer's
/// instances
const MODEL_INSTANCE: [Attribute; 8] = [
    Attribute {
        location: 3,
        format: Format::Float32x3,
        offset: 0,
    },
    Attribute {
        location: 4,
        format: Format::Float32x3,
        offset: 12,
    },
    Attribute {
        location: 5,
        format: Format::Float32x3,
        offset: 24,
    },
    Attribute {
        location: 6,
        format: Format::Float32x3,
        offset: 36,
    },
    Attribute {
        location: 7,
        format: Format::Float32x3,
        offset: 48,
    },
    Attribute {
        location: 8,
        format: Format::Float32x2,
        offset: 60,
    },
    Attribute {
        location: 9,
        format: Format::Float32x4,
        offset: 68,
    },
    Attribute {
        location: 12,
        format: Format::Float32,
        offset: 84,
    },
];

/// A model's vertices, then its instances
pub(super) const MODEL_PLAIN: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 20,
        attributes: &MODEL_VERTEX,
        rate: Rate::Vertex,
    },
    VertexBuffer {
        stride: MODEL_INSTANCE_BYTES,
        attributes: &MODEL_INSTANCE,
        rate: Rate::Instance,
    },
];

/// The same, then the features of its vertices
pub(super) const MODEL_FEATURED: [VertexBuffer; 3] = [
    MODEL_PLAIN[0],
    MODEL_PLAIN[1],
    VertexBuffer {
        stride: 4,
        attributes: &[Attribute {
            location: 2,
            format: Format::Float32,
            offset: 0,
        }],
        rate: Rate::Vertex,
    },
];

/// The same, then the skin of its vertices (`meshes::vertices::skin`), which is their palette entries, weights and
/// feature
pub(super) const MODEL_SKINNED: [VertexBuffer; 3] = [
    MODEL_PLAIN[0],
    MODEL_PLAIN[1],
    VertexBuffer {
        stride: 20,
        attributes: &[
            Attribute {
                location: 10,
                format: Format::Uint16x4,
                offset: 0,
            },
            Attribute {
                location: 11,
                format: Format::Unorm16x4,
                offset: 8,
            },
            Attribute {
                location: 2,
                format: Format::Float32,
                offset: 16,
            },
        ],
        rate: Rate::Vertex,
    },
];

/// A model's steps from a vertex entry point
struct ModelSteps {
    /// Its depth is written
    opaque: [Step; 1],
    /// Its depth is tested only, so the glass hides nothing behind it, and its two faces do not fight
    glass: [Step; 1],
    /// Its glow at night, added on the faces drawn
    lights: [Step; 1],
    pick: [Step; 1],
    /// Its depth, in a scene's depth
    depth: [Step; 1],
}

impl ModelSteps {
    const fn of(vertex: &'static str) -> Self {
        Self {
            opaque: [model_step((vertex, "fragment"), true, Compare::LessEqual, Blend::Alpha)],
            glass: [model_step(
                (vertex, "fragment"),
                false,
                Compare::LessEqual,
                Blend::Alpha,
            )],
            lights: [model_step(
                (vertex, "fragment_lights"),
                false,
                Compare::Equal,
                Blend::Add,
            )],
            pick: [model_step(
                (vertex, "fragment_pick"),
                true,
                Compare::LessEqual,
                Blend::Replace,
            )],
            depth: [model_step(
                (vertex, "fragment_clip_depth"),
                true,
                Compare::LessEqual,
                Blend::Replace,
            )],
        }
    }
}

/// A model's step, from `vertex` to `fragment`
pub(super) const fn model_step(
    (vertex, fragment): (&'static str, &'static str),
    depth_write: bool,
    compare: Compare,
    blend: Blend,
) -> Step {
    Step {
        vertex,
        fragment,
        depth_write,
        compare,
        stencil: Stencil::None,
        colors: true,
        blend,
    }
}

const PLAIN_MODEL: ModelSteps = ModelSteps::of("vertex_plain");

const FEATURED_MODEL: ModelSteps = ModelSteps::of("vertex");

const SKINNED_MODEL: ModelSteps = ModelSteps::of("vertex_skinned");

/// A model's steps in `pass`, according to its vertices, to whether it is glass and to the part of its draws it is
pub(super) const fn model_steps(
    (vertices, glass, part): (ModelVertices, bool, ModelPart),
    pass: Pass,
) -> &'static [Step] {
    let steps = match vertices {
        ModelVertices::Plain => &PLAIN_MODEL,
        ModelVertices::Featured => &FEATURED_MODEL,
        ModelVertices::Skinned => &SKINNED_MODEL,
    };

    match (part, pass, glass) {
        (ModelPart::Seen, Pass::Color, false) => &steps.opaque,
        (ModelPart::Seen, Pass::Color, true) => &steps.glass,
        (ModelPart::Lit, Pass::Lights, _) => &steps.lights,
        (ModelPart::Picked, Pass::Pick, _) => &steps.pick,
        // The glass casts no shadow
        (ModelPart::Shadow, Pass::Depth, false) => &steps.depth,
        _ => &[],
    }
}
