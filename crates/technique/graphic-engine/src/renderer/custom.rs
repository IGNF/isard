//! Materials an application describes at run time (a shader layer's: its own WGSL, its vertices' attributes, how it is
//! drawn), drawn by any backend as isard's own (`Material::Custom`). A description is interned once (`intern`): the
//! backends ask its shader, its vertices and its steps as they ask one of isard's materials, through its id.
//! Descriptions alike share one id, so that a layer made again with the same shader makes no new pipeline.
//!
//! Two kinds: geometry of the application's own (`CustomMaterial`: a shader layer), and the ground's tiles drawn again
//! with the application's fragment (`GroundMaterial`: a ground layer). What a layer drawing one holds and lists is
//! `draws`' and `ground`'s, their uniforms and textures `inputs`'.
//!
//! What a description costs is the backends' (its module, its pipelines): the layers drawing it hold it
//! (`CustomRef`, counted), and once none does (`in_use`) the backends let theirs go, made again if it comes back. The
//! description itself (some kilobytes of text) stays interned as long as the program runs, for the shader layers and
//! the ground layers alike: bounded by the shaders an application writes, not for one that generates a new text again
//! and again, which should write what changes in its uniforms.

pub mod draws;
pub mod ground;
pub mod inputs;

use super::draw::{Material, Pass};
use crate::shaders::reflected::{LAYER_ENTRIES, LAYER_UNIFORMS, VIEW_UNIFORMS};
use isard_rhi::pipeline::{
    Attribute, Blend, Compare, Format, Rate, Stencil, Step, Topology, VertexBuffer, Vertices, Winding,
};
use isard_rhi::reflect::{Binding, Dimension, Reflected, Sample, Sampling};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// An attribute of a custom material's vertices (or instances): its name in the shader's `struct Vertex`, its numbers a
/// vertex (1 to 4: `f32` to `vec4<f32>`), whether it steps per instance. Interleaved: the vertices' attributes in one
/// buffer, the instances' in another, each in their order (`CustomMaterial::interleave`)
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomAttribute {
    /// Its name in `struct Vertex`
    pub name: String,
    /// Its numbers a vertex, 1 to 4
    pub size: u8,
    /// Stepped per instance, not per vertex
    pub instanced: bool,
}

/// A texture of a custom material: its name in the WGSL, its texels' format, a 2D array (else a 2D texture). Bound
/// from binding 2 of its group, in their order, after its uniforms (1); the samplers after them all (`SAMPLERS`)
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomTexture {
    /// Its name in the WGSL
    pub name: String,
    /// Its texels' format
    pub format: isard_rhi::memory::ArrayFormat,
    /// A 2D array, its layers read by index (`texture_2d_array`)
    pub array: bool,
}

/// Textures a custom material takes at most: its group's objects past its uniforms (as the page's WGSL's)
pub const MAX_TEXTURES: usize = isard_rhi::memory::GROUP_OBJECTS - 1;

/// The bindings of the samplers of a custom material's group: `isard_linear`, `isard_nearest` (the backend's, past the
/// objects: a group binds object `i` at binding `i + 1`)
pub const SAMPLERS: (u32, u32) = (MAX_TEXTURES as u32 + 2, MAX_TEXTURES as u32 + 3);

/// How a custom material's primitives are made
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CustomTopology {
    /// Three vertices a triangle
    Triangles,
    /// A strip of triangles
    TriangleStrip,
    /// Two vertices a segment
    Lines,
    /// A line through the vertices
    LineStrip,
    /// A point each
    Points,
}

/// How a custom material's colors are laid over the frame
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CustomBlend {
    /// Over what is behind, by their alpha (as the other layers)
    Alpha,
    /// Added to what is behind (glows, particles)
    Additive,
    /// Replacing it
    Opaque,
}

/// A material an application describes: its WGSL (`fn vertex(v: Vertex)` and `fn fragment`, after the view's, `struct
/// Vertex` of its attributes, `isard` and its functions, and its inputs' declarations: a page's shader layer's
/// module, `Shader::PageGeometry`), its vertices' attributes, its primitives, its blending, whether it is solid (writes
/// the depth, casts the sun's shadows) and culls its back faces
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomMaterial {
    /// The application's WGSL
    pub code: String,
    /// Its own uniforms, each a name and its WGSL type, read as `u.<name>` (group 1, binding 1)
    pub uniforms: Vec<(String, String)>,
    /// Its textures, from binding 2
    pub textures: Vec<CustomTexture>,
    /// Its vertices' attributes, at locations 0 and up, interleaved in two buffers: the vertices', the instances'
    pub attributes: Vec<CustomAttribute>,
    /// Its primitives
    pub topology: CustomTopology,
    /// How its colors blend
    pub blend: CustomBlend,
    /// Solid: writes the frame's depth and the scene's
    pub solid: bool,
    /// Its back faces culled (counterclockwise on screen its front)
    pub cull: bool,
    /// Drawn into the picking pass, as its features `isard_color` gives
    pub pickable: bool,
}

/// Attributes a custom material takes at most (a page's shader layer's): half of the 16 every WebGPU device takes
pub const MAX_ATTRIBUTES: usize = 8;

impl CustomMaterial {
    /// The vertices' buffer (or the instances', `instanced`) from each attribute's numbers (`arrays`, one an attribute
    /// in their order, those of the other rate ignored): interleaved as its vertex buffer reads them, as many steps as
    /// the shortest holds
    #[must_use]
    pub fn interleave(&self, arrays: &[&[f32]], instanced: bool) -> Vec<f32> {
        let own: Vec<(usize, &[f32])> = self
            .attributes
            .iter()
            .zip(arrays)
            .filter(|(a, _)| a.instanced == instanced)
            .map(|(a, values)| (usize::from(a.size.clamp(1, 4)), *values))
            .collect();
        let steps = own.iter().map(|(size, values)| values.len() / size).min().unwrap_or(0);

        (0..steps)
            .flat_map(|k| {
                own.iter()
                    .flat_map(move |(size, values)| &values[k * size..(k + 1) * size])
            })
            .copied()
            .collect()
    }
}

/// A material an application describes for the ground: its WGSL (`fn ground(offset: vec2f) -> vec4f`, the color of the
/// ground at a Mercator offset from the layer's anchor, premultiplied), run as the fragment of the ground's own tiles
/// drawn again (`Shader::Ground`), so that it lies on the relief exactly as the ground does
#[derive(Clone, Debug, PartialEq)]
pub struct GroundMaterial {
    /// The application's WGSL
    pub code: String,
    /// Its own uniforms, each a name and its WGSL type, read as `u.<name>` (group 2, binding 1)
    pub uniforms: Vec<(String, String)>,
    /// Its textures, from binding 2
    pub textures: Vec<CustomTexture>,
    /// The body's circumference in metres (`ISARD_CIRCUMFERENCE` in its WGSL)
    pub circumference: f64,
    /// Over a ground in relief: its depth tested against the ground's, drawn just before (flat, drawn over it all)
    pub lifted: bool,
}

/// The bytes of a ground material's engine uniforms (`isard` in its WGSL, group 2 binding 0: `Shader::Ground`)
pub const GROUND_ISARD_UNIFORMS: u64 = 64;

/// What an application described, of either kind
#[derive(Clone, Debug, PartialEq)]
enum Described {
    /// Geometry of its own (a shader layer)
    Geometry(CustomMaterial),
    /// The ground's tiles drawn again (a ground layer)
    Ground(GroundMaterial),
}

impl Described {
    /// Its own uniforms and its textures, and the group they are bound in (after the view's, and for the ground after
    /// the ground's own)
    fn inputs(&self) -> (&[(String, String)], &[CustomTexture], u32) {
        match self {
            Self::Geometry(material) => (&material.uniforms, &material.textures, 1),
            Self::Ground(material) => (&material.uniforms, &material.textures, 2),
        }
    }
}

/// A custom material's id, once interned (`intern`): what `Material::Custom` holds
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CustomId(u32);

/// What the backends ask of an interned material, made once: its whole WGSL, its vertices, its steps per pass
pub(crate) struct Interned {
    material: Described,
    pub(crate) source: &'static str,
    pub(crate) vertices: Vertices,
    pub(crate) color: &'static [Step],
    pub(crate) depth: &'static [Step],
    pub(crate) pick: &'static [Step],
    pub(crate) passes: super::draw::Passes,
    /// The layers holding it (`CustomRef`)
    users: AtomicUsize,
}

/// A layer's hold on its custom material: counted while it lives (`in_use`), so that the backends keep what they made
/// of it; cloned, held once more
#[derive(Debug)]
pub struct CustomRef(CustomId);

impl CustomRef {
    /// Its id
    #[must_use]
    pub fn id(&self) -> CustomId {
        self.0
    }

    /// Its material, as the layer's draws name it
    #[must_use]
    pub fn material(&self) -> Material {
        Material::Custom(self.0)
    }
}

impl Clone for CustomRef {
    fn clone(&self) -> Self {
        get(self.0).users.fetch_add(1, Ordering::Relaxed);

        Self(self.0)
    }
}

impl Drop for CustomRef {
    fn drop(&mut self) {
        get(self.0).users.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether a layer still holds the custom material `id`: else a backend lets what it made of it go (its module, its
/// pipelines), made again if the material comes back
#[must_use]
pub fn in_use(id: CustomId) -> bool {
    get(id).users.load(Ordering::Relaxed) > 0
}

/// The materials interned in the program's life, by id
fn registry() -> &'static Mutex<Vec<&'static Interned>> {
    static REGISTRY: OnceLock<Mutex<Vec<&'static Interned>>> = OnceLock::new();

    REGISTRY.get_or_init(Mutex::default)
}

/// A hold on it: on the id of an alike description interned before, else of a new one, its shader, vertices and steps
/// made
///
/// # Errors
///
/// Its uniforms not laid out (a name not WGSL's, a type it does not take), a texture's name not WGSL's, more textures
/// than `MAX_TEXTURES`, WGSL declaring again a name of the engine's
pub fn intern(material: CustomMaterial) -> Result<CustomRef, String> {
    if let Some(attribute) = material.attributes.iter().find(|a| !attribute_name(&a.name)) {
        return Err(format!("attribute {:?}: not a name it takes", attribute.name));
    }
    if let Some(attribute) = material.attributes.iter().find(|a| !(1..=4).contains(&a.size)) {
        return Err(format!(
            "attribute {}: {} numbers a vertex (1 to 4)",
            attribute.name, attribute.size
        ));
    }
    if material.attributes.len() > MAX_ATTRIBUTES {
        return Err(format!("too many attributes ({MAX_ATTRIBUTES} at most)"));
    }

    intern_described(&Described::Geometry(material))
}

/// The same of a ground material
///
/// # Errors
///
/// Its uniforms not laid out, a texture's name not WGSL's, more textures than `MAX_TEXTURES`, WGSL declaring again a
/// name of the engine's
pub fn intern_ground(material: GroundMaterial) -> Result<CustomRef, String> {
    intern_described(&Described::Ground(material))
}

/// A hold on `described`, its inputs checked: interned when no alike description was
fn intern_described(described: &Described) -> Result<CustomRef, String> {
    let (uniforms, textures, _) = described.inputs();

    crate::shaders::inputs::UniformLayout::new(uniforms)?;
    if let Some(texture) = textures.iter().find(|t| !crate::shaders::inputs::is_wgsl_name(&t.name)) {
        return Err(format!("texture {:?}: not a WGSL name", texture.name));
    }
    if textures.len() > MAX_TEXTURES {
        return Err(format!("{} textures: {MAX_TEXTURES} at most", textures.len()));
    }

    let mut registry = registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let known = registry.iter().position(|interned| interned.material == *described);
    let k = if let Some(k) = known {
        k
    } else {
        let interned = match described {
            Described::Geometry(material) => made(material)?,
            Described::Ground(material) => made_ground(material)?,
        };

        registry.push(Box::leak(Box::new(interned)));
        registry.len() - 1
    };
    let id = CustomId(k as u32);

    registry[id.0 as usize].users.fetch_add(1, Ordering::Relaxed);

    Ok(CustomRef(id))
}

/// An interned material, by its id (one `intern` gave)
pub(crate) fn get(id: CustomId) -> &'static Interned {
    let registry = registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    registry
        .get(id.0 as usize)
        .copied()
        .unwrap_or_else(|| unreachable!("a custom material's id from intern"))
}

impl CustomTopology {
    /// The topology of these primitives
    const fn topology(self) -> Topology {
        match self {
            Self::Triangles => Topology::Triangles,
            Self::TriangleStrip => Topology::Strip,
            Self::Lines => Topology::Lines,
            Self::LineStrip => Topology::LineStrip,
            Self::Points => Topology::Points,
        }
    }
}

/// What the module of custom material `id` declares (`isard_rhi::reflect`), from its description rather than read from
/// its WGSL (naga is not in the web's engine): the view (group 0, as every module reads it); for a ground material the
/// ground's own group (1: its draw's uniforms, the relief's heights, as the ground's vertex reads them); then the
/// material's group (1, or 2 over the ground): the engine's uniforms (binding 0), the application's (`u`, binding 1),
/// its textures (2 and up), the samplers (`SAMPLERS`). The application's entry points read all of it, the engine's
/// what they read (`LAYER_ENTRIES`, the ground's vertex). Its resources are those naga reads of its module
/// (`tests/shaders.rs`)
pub(crate) fn reflected(id: CustomId) -> Reflected {
    let interned = get(id);
    let (uniforms, described, group) = interned.material.inputs();
    let textures = described.iter().enumerate().map(|(k, t)| {
        let sample = match t.format.sample() {
            "u32" => Sample::Uint,
            "i32" => Sample::Sint,
            _ => Sample::Float {
                filterable: t.format.filterable(),
            },
        };
        let dimension = if t.array { Dimension::D2Array } else { Dimension::D2 };

        (group, 2 + k as u32, Binding::Texture(sample, dimension))
    });
    let (engine, entries, unread): EngineReads = match &interned.material {
        Described::Geometry(_) => (&LAYER_RESOURCES, LAYER_ENTRIES, &[]),
        Described::Ground(_) => (&GROUND_RESOURCES, GROUND_ENTRIES, &GROUND_FRAGMENT_UNREAD),
    };
    let resources: Vec<(u32, u32, Binding)> = std::iter::once((0, 0, Binding::Uniforms(VIEW_UNIFORMS)))
        .chain(engine.iter().copied())
        // Its uniforms when it declares some: else `u` is a placeholder no code reads, and its draws bind no buffer
        // there
        .chain((!uniforms.is_empty()).then_some((group, 1, Binding::Uniform)))
        .chain(textures)
        .chain([
            (group, SAMPLERS.0, Binding::Sampler(Sampling::Linear)),
            (group, SAMPLERS.1, Binding::Sampler(Sampling::Nearest)),
        ])
        .collect();
    let mut names: Vec<&str> = [interned.color, interned.depth, interned.pick]
        .iter()
        .flat_map(|steps| steps.iter().flat_map(|step| [step.vertex, step.fragment]))
        .collect();

    names.sort_unstable();
    names.dedup();

    // The engine's entry points read what they read in every custom module; the page's code is not read: all of it
    // but what its stage cannot (`unread`)
    let uses = names
        .into_iter()
        .map(|name| {
            let used = match entries.iter().find(|(entry, _)| *entry == name) {
                Some((_, read)) => resources
                    .iter()
                    .map(|(group, at, _)| read.contains(&(*group, *at)))
                    .collect(),
                None => resources
                    .iter()
                    .map(|(group, at, _)| !unread.contains(&(*group, *at)))
                    .collect(),
            };

            (name.to_owned(), used)
        })
        .collect();

    Reflected { uses, resources }
}

/// Of a kind of custom material: the engine's own resources in its module, the engine's entry points with what each
/// reads, and what the application's entry points cannot read
type EngineReads = (
    &'static [(u32, u32, Binding)],
    &'static [(&'static str, &'static [(u32, u32)])],
    &'static [(u32, u32)],
);

/// What a shader layer's module declares besides the view and the application's inputs: the engine's uniforms of the
/// layer
const LAYER_RESOURCES: [(u32, u32, Binding); 1] = [(1, 0, Binding::Uniforms(LAYER_UNIFORMS))];

/// What a ground material's module declares besides the view and the application's inputs: the ground's own group (its
/// draw's uniforms and the relief's heights: `shaders/layers/raster/vertex.wgsl`), the engine's uniforms of the layer
const GROUND_RESOURCES: [(u32, u32, Binding); 3] = [
    (1, 0, Binding::Uniforms(crate::renderer::ground::GROUND_UNIFORMS)),
    (
        1,
        3,
        Binding::Texture(Sample::Float { filterable: false }, Dimension::D2Array),
    ),
    (2, 0, Binding::Uniforms(GROUND_ISARD_UNIFORMS)),
];

/// The engine's entry point in a ground material's module: the ground's vertex, with the resources it reads
const GROUND_ENTRIES: &[(&str, &[(u32, u32)])] = &[("vertex", &[(0, 0), (1, 0), (1, 3)])];

/// What a ground material's fragment does not read: the relief's heights, the vertex's alone
const GROUND_FRAGMENT_UNREAD: [(u32, u32); 1] = [(1, 3)];

/// Whether an attribute can be named so: a WGSL name, not the engine's (`isard…`) nor `Vertex`'s own
fn attribute_name(name: &str) -> bool {
    crate::shaders::inputs::is_wgsl_name(name)
        && !name.starts_with("isard")
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name != "vertex_index"
        && name != "instance_index"
}

/// The declarations of a material's inputs in `group`: its uniforms (`u`, binding 1), its textures (2 and up), the
/// samplers (`SAMPLERS`)
fn inputs(uniforms: &[(String, String)], textures: &[CustomTexture], group: u32) -> String {
    let layout = crate::shaders::inputs::UniformLayout::new(uniforms)
        .unwrap_or_else(|e| unreachable!("uniforms checked by intern: {e}"));
    let textures = textures.iter().enumerate().fold(String::new(), |mut out, (k, t)| {
        let kind = if t.array { "texture_2d_array" } else { "texture_2d" };
        let _ = writeln!(
            out,
            "@group({group}) @binding({}) var {}: {kind}<{}>;",
            2 + k,
            t.name,
            t.format.sample()
        );

        out
    });

    format!(
        "{}{textures}@group({group}) @binding({}) var isard_linear: sampler;\n@group({group}) @binding({}) var isard_nearest: sampler;\n",
        layout.wgsl(group),
        SAMPLERS.0,
        SAMPLERS.1
    )
}

/// A ground material's interned form: the ground's module with its fragment the application's (`Shader::Ground`), the
/// ground's own vertices, one step in the frame's colors: premultiplied over the ground, its depth never written; in
/// relief tested against the ground's (the same depth: the vertex is the ground's, `@invariant`)
fn made_ground(material: &GroundMaterial) -> Result<Interned, String> {
    let inputs = inputs(&material.uniforms, &material.textures, 2);
    let shader = crate::shaders::Shader::Ground {
        inputs: &inputs,
        circumference: material.circumference,
        code: &material.code,
    };

    shader.check_names()?;

    let source = shader.source();
    let step = Step {
        vertex: "vertex",
        fragment: "isard_fragment",
        depth_write: false,
        compare: if material.lifted {
            Compare::LessEqual
        } else {
            Compare::Always
        },
        stencil: Stencil::None,
        colors: true,
        blend: Blend::Premultiplied,
    };

    Ok(Interned {
        material: Described::Ground(material.clone()),
        source: Box::leak(source.into_boxed_str()),
        vertices: Material::Ground {
            lifted: material.lifted,
        }
        .vertices(),
        color: Box::leak(Box::new([step])),
        depth: &[],
        pick: &[],
        passes: super::draw::Passes::NONE.with(Pass::Color),
        users: AtomicUsize::new(0),
    })
}

/// Its interned form: the WGSL whole (the view's, `struct Vertex` of its attributes, the prelude, its own), its vertex
/// buffers (one of the vertices' attributes, one of the instances'), its steps by pass; an error when its WGSL declares
/// a name again (`Shader::check_names`)
fn made(material: &CustomMaterial) -> Result<Interned, String> {
    let fields = material
        .attributes
        .iter()
        .enumerate()
        .fold(String::new(), |mut fields, (k, a)| {
            let _ = writeln!(fields, "  @location({k}) {}: {},", a.name, wgsl_type(a.size));
            fields
        });
    let vertex = format!(
        "struct Vertex {{\n{fields}  @builtin(vertex_index) vertex_index: u32,\n  @builtin(instance_index) instance_index: u32,\n}}\n"
    );
    let inputs = inputs(&material.uniforms, &material.textures, 1);
    let shader = crate::shaders::Shader::PageGeometry {
        vertex: &vertex,
        inputs: &inputs,
        code: &material.code,
    };

    shader.check_names()?;

    let source = shader.source();
    // Its attributes interleaved: those of the vertices in one buffer, those of the instances in another, each at its
    // offset in its own, at its location among all (their order); a buffer only for a rate one has
    let buffers: Vec<VertexBuffer> = [(Rate::Vertex, false), (Rate::Instance, true)]
        .into_iter()
        .filter_map(|(rate, instanced)| {
            let mut stride = 0;
            let attributes: Vec<Attribute> = material
                .attributes
                .iter()
                .enumerate()
                .filter(|(_, a)| a.instanced == instanced)
                .map(|(k, a)| {
                    let attribute = Attribute {
                        location: k as u32,
                        format: format_of(a.size),
                        offset: stride,
                    };

                    stride += 4 * u32::from(a.size.clamp(1, 4));
                    attribute
                })
                .collect();

            (!attributes.is_empty()).then(|| VertexBuffer {
                stride,
                attributes: Box::leak(attributes.into_boxed_slice()),
                rate,
            })
        })
        .collect();
    let topology = material.topology.topology();
    let step = |blend, depth_write| Step {
        vertex: "vertex",
        fragment: "fragment",
        depth_write,
        compare: Compare::LessEqual,
        stencil: Stencil::None,
        colors: true,
        blend,
    };
    let blend = match material.blend {
        CustomBlend::Alpha => Blend::Alpha,
        CustomBlend::Additive => Blend::Add,
        CustomBlend::Opaque => Blend::Replace,
    };
    let leak = |steps: Vec<Step>| -> &'static [Step] { Box::leak(steps.into_boxed_slice()) };
    let color = leak(vec![step(blend, material.solid)]);
    // Its depth packed in a color (`fragment_depth`, the view's), into a scene's depth: the sun's map, the camera's
    let depth = leak(if material.solid {
        vec![Step {
            fragment: "fragment_depth",
            ..step(Blend::Replace, true)
        }]
    } else {
        Vec::new()
    });
    let pick = leak(vec![step(Blend::Replace, true)]);
    let vertices = Vertices {
        buffers: Box::leak(buffers.into_boxed_slice()),
        topology,
        front: Winding::Counterclockwise,
        cull: material.cull,
    };

    let passes = super::draw::Passes::NONE.with(Pass::Color);
    let passes = if material.pickable {
        passes.with(Pass::Pick)
    } else {
        passes
    };

    Ok(Interned {
        passes: if material.solid {
            passes.with(Pass::Depth)
        } else {
            passes
        },
        source: Box::leak(source.into_boxed_str()),
        vertices,
        color,
        depth,
        pick,
        material: Described::Geometry(material.clone()),
        users: AtomicUsize::new(0),
    })
}

impl Interned {
    /// Its steps in `pass`: its colors in the frame and the picking pass, its depth if solid, nothing else
    pub(crate) fn steps(&self, pass: Pass) -> &'static [Step] {
        match pass {
            Pass::Color => self.color,
            Pass::Depth => self.depth,
            Pass::Pick => self.pick,
            _ => &[],
        }
    }
}

/// An attribute's WGSL type by its numbers a vertex
fn wgsl_type(size: u8) -> &'static str {
    ["f32", "vec2<f32>", "vec3<f32>", "vec4<f32>"][usize::from(size.clamp(1, 4)) - 1]
}

/// An attribute's format by its numbers a vertex
fn format_of(size: u8) -> Format {
    [Format::Float32, Format::Float32x2, Format::Float32x3, Format::Float32x4][usize::from(size.clamp(1, 4)) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intern_ok(material: CustomMaterial) -> CustomRef {
        intern(material).expect("a material well described")
    }

    fn material(code: &str) -> CustomMaterial {
        CustomMaterial {
            code: code.to_owned(),
            uniforms: vec![("tint".to_owned(), "vec4f".to_owned())],
            textures: vec![CustomTexture {
                name: "heights".to_owned(),
                format: isard_rhi::memory::ArrayFormat::R32Float,
                array: false,
            }],
            attributes: vec![
                CustomAttribute {
                    name: "position".to_owned(),
                    size: 3,
                    instanced: false,
                },
                CustomAttribute {
                    name: "color".to_owned(),
                    size: 4,
                    instanced: true,
                },
            ],
            topology: CustomTopology::Triangles,
            blend: CustomBlend::Alpha,
            solid: true,
            cull: false,
            pickable: true,
        }
    }

    #[test]
    fn alike_descriptions_share_an_id_and_their_vertices_are_laid_from_their_attributes() {
        let (a, b, c) = (
            intern_ok(material("// one")),
            intern_ok(material("// one")),
            intern_ok(material("// two")),
        );
        let interned = get(a.0);

        assert_eq!(a.0, b.0);
        assert_ne!(a.0, c.0);
        assert_eq!(interned.vertices.buffers.len(), 2);
        assert_eq!(interned.vertices.buffers[1].stride, 16);
        assert_eq!(interned.vertices.buffers[1].rate, Rate::Instance);
        assert!(interned.source.contains("@location(0) position: vec3<f32>"));
        assert!(interned.source.contains("@location(1) color: vec4<f32>"));
        // Solid: its depth into a scene's, its colors writing the frame's depth
        assert_eq!(interned.steps(Pass::Depth).len(), 1);
        assert!(interned.steps(Pass::Color)[0].depth_write);
    }

    #[test]
    fn a_material_no_layer_holds_is_no_longer_in_use_and_comes_back_under_its_id() {
        let held = intern_ok(material("// held, let go"));
        let id = held.0;
        let again = held.clone();

        drop(held);
        assert!(in_use(id));

        drop(again);
        assert!(!in_use(id));

        let back = intern_ok(material("// held, let go"));

        assert_eq!(back.0, id);
        assert!(in_use(id));
    }

    #[test]
    fn the_attributes_are_interleaved_by_their_rate() {
        let mut m = material("// interleaved");

        m.attributes.push(CustomAttribute {
            name: "size".to_owned(),
            size: 1,
            instanced: false,
        });

        let positions = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        let colors = [9.0; 4];
        let sizes = [7.0, 8.0];

        assert_eq!(
            m.interleave(&[&positions, &colors, &sizes], false),
            vec![0.0, 1.0, 2.0, 7.0, 3.0, 4.0, 5.0, 8.0]
        );
        assert_eq!(m.interleave(&[&positions, &colors, &sizes], true), vec![9.0; 4]);

        let interned = get(intern_ok(m).0);

        // The position then the size in the vertices' buffer, the color alone in the instances'
        assert_eq!(interned.vertices.buffers[0].stride, 16);
        assert_eq!(interned.vertices.buffers[0].attributes[1].offset, 12);
        assert_eq!(interned.vertices.buffers[0].attributes[1].location, 2);
        assert_eq!(interned.vertices.buffers[1].stride, 16);
    }

    #[test]
    fn a_solid_one_packs_its_depth_and_a_pickable_one_is_picked() {
        let solid = intern_ok(material("// solid"));
        let interned = get(solid.0);

        // Into a scene's depth (the sun's map, the camera's) as the other solid materials: packed in a color
        assert_eq!(interned.depth.len(), 1);
        assert_eq!(interned.depth[0].fragment, "fragment_depth");
        assert!(interned.depth[0].colors);
        assert!(interned.passes.has(Pass::Pick));

        let mut hidden = material("// not picked");

        hidden.pickable = false;
        assert!(!get(intern_ok(hidden).0).passes.has(Pass::Pick));
    }

    #[test]
    fn its_inputs_are_declared_after_isard_and_checked() {
        let held = intern_ok(material("// inputs"));
        let source = get(held.0).source;

        assert!(source.contains("tint: vec4<f32>"));
        assert!(source.contains("@group(1) @binding(1) var<uniform> u: Uniforms;"));
        assert!(source.contains("@group(1) @binding(2) var heights: texture_2d<f32>;"));

        let mut wrong = material("// a wrong uniform");

        wrong.uniforms = vec![("tint".to_owned(), "vec5f".to_owned())];
        assert!(intern(wrong).is_err());
    }
}
