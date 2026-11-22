//! Materials an application describes at run time (a shader layer's: its own WGSL, its vertices' attributes, how it is
//! drawn), drawn by any backend as the core's own (`Material::Custom`). A description is interned once (`intern`): the
//! backends ask its shader, its vertices and its steps as they ask a core material's, through its id. Descriptions
//! alike share one id, so that a layer made again with the same shader makes no new pipeline.
//!
//! What a description costs is the backends' (its module, its pipelines): the layers drawing it hold it
//! (`CustomRef`, counted), and once none does (`in_use`) the backends let theirs go, made again if it comes back. The
//! description itself (some kilobytes of text) stays interned, bounded by the shaders an application writes.

use super::Pass;
use super::material::{
    Attribute, Blend, Compare, Format, Rate, Stencil, Step, Topology, VertexBuffer, Vertices, Winding,
};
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
    /// The declarations of its own uniforms and textures (group 1 from binding 1, as `isard`'s group binds them)
    pub inputs: String,
    /// Its vertices' attributes, a vertex buffer each, at locations 0 and up
    pub attributes: Vec<CustomAttribute>,
    /// Its primitives
    pub topology: CustomTopology,
    /// How its colors blend
    pub blend: CustomBlend,
    /// Solid: writes the frame's depth and the scene's
    pub solid: bool,
    /// Its back faces culled (counterclockwise on screen its front)
    pub cull: bool,
}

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

/// A custom material's id, once interned (`intern`): what `Material::Custom` holds
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CustomId(u32);

/// What the backends ask of an interned material, made once: its whole WGSL, its vertices, its steps per pass
pub(crate) struct Interned {
    material: CustomMaterial,
    pub(crate) source: &'static str,
    pub(crate) vertices: Vertices,
    pub(crate) color: &'static [Step],
    pub(crate) depth: &'static [Step],
    pub(crate) pick: &'static [Step],
    pub(crate) passes: super::Passes,
    /// The layers holding it (`CustomRef`)
    users: AtomicUsize,
}

/// A layer's hold on its custom material: counted while it lives (`in_use`), so that the backends keep what they made of
/// it; cloned, held once more
#[derive(Debug)]
pub struct CustomRef(CustomId);

impl CustomRef {
    /// Its material, as the layer's draws name it
    #[must_use]
    pub fn material(&self) -> super::Material {
        super::Material::Custom(self.0)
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
#[must_use]
pub fn intern(material: CustomMaterial) -> CustomRef {
    let mut registry = registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let k = registry
        .iter()
        .position(|interned| interned.material == material)
        .unwrap_or_else(|| {
            registry.push(Box::leak(Box::new(made(material))));
            registry.len() - 1
        });
    let id = CustomId(k as u32);

    registry[id.0 as usize].users.fetch_add(1, Ordering::Relaxed);

    CustomRef(id)
}

/// An interned material, by its id (one `intern` gave)
pub(crate) fn get(id: CustomId) -> &'static Interned {
    let registry = registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    registry
        .get(id.0 as usize)
        .copied()
        .unwrap_or_else(|| unreachable!("a custom material's id from intern"))
}

/// Its interned form: the WGSL whole (the view's, `struct Vertex` of its attributes, the prelude, its own), a vertex
/// buffer an attribute, its steps by pass
fn made(material: CustomMaterial) -> Interned {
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
    let source = super::shaders::Shader::PageGeometry {
        vertex: &vertex,
        inputs: &material.inputs,
        code: &material.code,
    }
    .source();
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
    let topology = match material.topology {
        CustomTopology::Triangles => Topology::Triangles,
        CustomTopology::TriangleStrip => Topology::Strip,
        CustomTopology::Lines => Topology::Lines,
        CustomTopology::LineStrip => Topology::LineStrip,
        CustomTopology::Points => Topology::Points,
    };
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
    let depth = leak(if material.solid {
        vec![Step {
            colors: false,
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

    let passes = super::Passes::NONE.with(Pass::Color).with(Pass::Pick);

    Interned {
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
        material,
        users: AtomicUsize::new(0),
    }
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

    fn material(code: &str) -> CustomMaterial {
        CustomMaterial {
            code: code.to_owned(),
            inputs: String::new(),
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
        }
    }

    #[test]
    fn alike_descriptions_share_an_id_and_their_vertices_are_laid_from_their_attributes() {
        let (a, b, c) = (
            intern(material("// one")),
            intern(material("// one")),
            intern(material("// two")),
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
        let held = intern(material("// held, let go"));
        let id = held.0;
        let again = held.clone();

        drop(held);
        assert!(in_use(id));

        drop(again);
        assert!(!in_use(id));

        let back = intern(material("// held, let go"));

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

        let interned = get(intern(m).0);

        // The position then the size in the vertices' buffer, the color alone in the instances'
        assert_eq!(interned.vertices.buffers[0].stride, 16);
        assert_eq!(interned.vertices.buffers[0].attributes[1].offset, 12);
        assert_eq!(interned.vertices.buffers[0].attributes[1].location, 2);
        assert_eq!(interned.vertices.buffers[1].stride, 16);
    }
}
