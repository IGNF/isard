//! The WGSL modules on Metal: each translated to the Metal Shading Language by naga, from the core's source
//! (`isard_core::draw::shaders`, the one wgpu takes as it is). Each resource a module binds, `@group(g) @binding(b)`, is
//! given a slot of its kind's argument table (`Slot`), numbered in the order of the groups and bindings: the encoder
//! binds a group's objects at these slots. The vertex buffers take the buffer table from its top down
//! (`vertex_buffer`), past the resources.

use isard_core::draw::shaders::Shader;
use naga::back::msl;
use naga::valid::{Capabilities, ValidationFlags, Validator};
use std::collections::BTreeMap;

/// The version of the Metal Shading Language the modules are written in: macOS 12, iOS 15
const LANGUAGE: (u8, u8) = (2, 4);

/// What the modules may use past WGSL's core: halves packed in a `u32` (`unpack2x16float`, the splats'), which Metal
/// has natively and wgpu gives every device
const CAPABILITIES: Capabilities = Capabilities::SHADER_FLOAT16_IN_FLOAT32;

/// The buffers of a stage's argument table (Metal's limit)
const BUFFERS: u8 = 31;

/// Where a resource is bound on Metal: an index of its kind's argument table
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A uniform or storage buffer
    Buffer(u8),
    /// A texture
    Texture(u8),
    /// A sampler
    Sampler(u8),
    /// A comparison sampler (`sampler_comparison`: a depth map read compared, the sun's)
    Comparison(u8),
    /// A sampler of the nearest texel (`isard_nearest`: the page's WGSL's, a custom material's)
    Nearest(u8),
}

/// What a module's texture binding reads: an empty one of its kind is bound where the scene leaves its slot empty
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureKind {
    /// A 2D texture of floats (or normalized integers)
    Float,
    /// A 2D texture of unsigned integers (a page table)
    Uint,
    /// A 2D array of floats (a pool of tiles)
    FloatArray,
    /// Another kind (a cube, a depth texture): no empty one made for it
    Other,
}

/// A module in MSL
#[derive(Debug)]
pub struct Translated {
    /// Its source, for `newLibraryWithSource`
    pub source: String,
    /// The Metal name of each entry point, by its WGSL name
    pub entry_points: BTreeMap<String, String>,
    /// The slot of each resource, by its group and binding
    pub slots: BTreeMap<(u32, u32), Slot>,
    /// The slot of the buffer of the storage buffers' sizes (a `u32` each, in the order of their declarations), which
    /// a module reading a runtime-sized array's length takes: right after the resources' buffers
    pub sizes: u8,
    /// The kind of each texture binding, by its group and binding
    pub textures: BTreeMap<(u32, u32), TextureKind>,
    /// The storage buffers whose runtime-sized arrays the module reads the length of (`arrayLength`), by group and
    /// binding, in the order of the sizes' buffer (`sizes`: naga's, a `u32` each, in the order of their declarations)
    pub runtime_arrays: Vec<(u32, u32)>,
}

impl Translated {
    /// The Metal name of the entry point `name` of the WGSL
    #[must_use]
    pub fn entry_point(&self, name: &str) -> Option<&str> {
        self.entry_points.get(name).map(String::as_str)
    }
}

/// The slot of the vertex buffer `index` of a pipeline (`@location`s read from it): from the top of the buffer table
/// down, past the resources' buffers
#[must_use]
pub const fn vertex_buffer(index: u8) -> u8 {
    BUFFERS - 1 - index
}

/// `shader` in MSL: parsed, validated, its overrides given `constants` (a material's: a model's `TEXTURED`) and
/// their defaults past them, each resource given its slot
///
/// # Errors
///
/// What naga says of a module it cannot parse, validate or translate, or one binding more buffers than Metal has
pub fn translate(shader: &Shader, constants: &[(&str, f64)]) -> Result<Translated, String> {
    let wgsl = shader.source();
    let module = naga::front::wgsl::parse_str(&wgsl).map_err(|e| e.emit_to_string(&wgsl))?;
    let info = Validator::new(ValidationFlags::all(), CAPABILITIES)
        .validate(&module)
        .map_err(|e| e.emit_to_string(&wgsl))?;
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        &module,
        &info,
        None,
        &constants
            .iter()
            .map(|&(name, value)| (name.to_owned(), value))
            .collect(),
    )
    .map_err(|e| e.to_string())?;
    let slots = slots(&module)?;
    let textures = textures(&module);
    let sizes = slots.values().filter(|slot| matches!(slot, Slot::Buffer(_))).count() as u8;
    let resources: msl::BindingMap = slots
        .iter()
        .map(|(&(group, binding), &slot)| {
            (
                naga::ResourceBinding { group, binding },
                target(slot, mutable(&module, group, binding)),
            )
        })
        .collect();
    let options = msl::Options {
        lang_version: LANGUAGE,
        per_entry_point_map: module
            .entry_points
            .iter()
            .map(|entry| {
                (
                    entry.name.clone(),
                    msl::EntryPointResources {
                        resources: resources.clone(),
                        immediates_buffer: None,
                        sizes_buffer: Some(sizes),
                    },
                )
            })
            .collect(),
        fake_missing_bindings: false,
        ..msl::Options::default()
    };
    let pipeline = msl::PipelineOptions {
        entry_point: None,
        allow_and_force_point_size: false,
        vertex_pulling_transform: false,
        vertex_buffer_mappings: Vec::new(),
        ..msl::PipelineOptions::default()
    };
    let (source, translation) = msl::write_string(&module, &info, &options, &pipeline).map_err(|e| e.to_string())?;
    let entry_points = module
        .entry_points
        .iter()
        .zip(translation.entry_point_names)
        .map(|(entry, name)| {
            name.map(|name| (entry.name.clone(), name))
                .map_err(|e| format!("{}: {e}", entry.name))
        })
        .collect::<Result<_, _>>()?;

    Ok(Translated {
        source,
        entry_points,
        slots,
        sizes,
        textures,
        runtime_arrays: runtime_arrays(&module),
    })
}

/// The bound globals of `module` holding a runtime-sized array (naga's sizes' buffer: one each, in their order)
fn runtime_arrays(module: &naga::Module) -> Vec<(u32, u32)> {
    let runtime = |ty: naga::Handle<naga::Type>| match &module.types[ty].inner {
        naga::TypeInner::Array {
            size: naga::ArraySize::Dynamic,
            ..
        } => true,
        naga::TypeInner::Struct { members, .. } => members.last().is_some_and(|last| {
            matches!(
                module.types[last.ty].inner,
                naga::TypeInner::Array {
                    size: naga::ArraySize::Dynamic,
                    ..
                }
            )
        }),
        _ => false,
    };

    module
        .global_variables
        .iter()
        .filter(|(_, global)| runtime(global.ty))
        .filter_map(|(_, global)| global.binding.map(|b| (b.group, b.binding)))
        .collect()
}

/// The kind of each texture binding of `module`
fn textures(module: &naga::Module) -> BTreeMap<(u32, u32), TextureKind> {
    module
        .global_variables
        .iter()
        .filter_map(|(_, global)| {
            let binding = global.binding?;
            let naga::TypeInner::Image { dim, arrayed, class } = module.types[global.ty].inner else {
                return None;
            };
            let kind = match (dim, arrayed, class) {
                (
                    naga::ImageDimension::D2,
                    false,
                    naga::ImageClass::Sampled {
                        kind: naga::ScalarKind::Uint,
                        ..
                    },
                ) => TextureKind::Uint,
                (
                    naga::ImageDimension::D2,
                    false,
                    naga::ImageClass::Sampled {
                        kind: naga::ScalarKind::Float,
                        ..
                    },
                ) => TextureKind::Float,
                (
                    naga::ImageDimension::D2,
                    true,
                    naga::ImageClass::Sampled {
                        kind: naga::ScalarKind::Float,
                        ..
                    },
                ) => TextureKind::FloatArray,
                _ => TextureKind::Other,
            };

            Some(((binding.group, binding.binding), kind))
        })
        .collect()
}

/// The slot of each resource of `module`, by kind, in the order of its groups and bindings
fn slots(module: &naga::Module) -> Result<BTreeMap<(u32, u32), Slot>, String> {
    let bound: BTreeMap<(u32, u32), (&naga::TypeInner, bool)> = module
        .global_variables
        .iter()
        .filter_map(|(_, global)| {
            global.binding.map(|b| {
                let nearest = global.name.as_deref() == Some("isard_nearest");

                ((b.group, b.binding), (&module.types[global.ty].inner, nearest))
            })
        })
        .collect();
    let (mut buffers, mut textures, mut samplers) = (0u8, 0u8, 0u8);
    let slots: BTreeMap<(u32, u32), Slot> = bound
        .into_iter()
        .map(|(at, (inner, nearest))| {
            let next = |n: &mut u8| {
                *n += 1;
                *n - 1
            };
            let slot = match inner {
                naga::TypeInner::Image { .. } => Slot::Texture(next(&mut textures)),
                naga::TypeInner::Sampler { comparison: true } => Slot::Comparison(next(&mut samplers)),
                naga::TypeInner::Sampler { .. } if nearest => Slot::Nearest(next(&mut samplers)),
                naga::TypeInner::Sampler { .. } => Slot::Sampler(next(&mut samplers)),
                _ => Slot::Buffer(next(&mut buffers)),
            };

            (at, slot)
        })
        .collect();

    // The resources' buffers and the sizes' below the vertex buffers' half
    if buffers >= BUFFERS / 2 {
        return Err(format!(
            "{buffers} buffers bound: the vertex buffers' half of the table taken"
        ));
    }

    Ok(slots)
}

/// Whether the resource at `group` and `binding` is written by the module (a storage buffer read and written)
fn mutable(module: &naga::Module, group: u32, binding: u32) -> bool {
    module.global_variables.iter().any(|(_, global)| {
        global.binding == Some(naga::ResourceBinding { group, binding })
            && matches!(global.space, naga::AddressSpace::Storage { access } if access.contains(naga::StorageAccess::STORE))
    })
}

/// naga's target of a slot
fn target(slot: Slot, mutable: bool) -> msl::BindTarget {
    let mut target = msl::BindTarget {
        mutable,
        ..msl::BindTarget::default()
    };

    match slot {
        Slot::Buffer(i) => target.buffer = Some(i),
        Slot::Texture(i) => target.texture = Some(i),
        Slot::Sampler(i) | Slot::Comparison(i) | Slot::Nearest(i) => {
            target.sampler = Some(msl::BindSamplerTarget::Resource(i));
        }
    }

    target
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page's effect, ground layer and shader layer, as small as they come
    const EFFECT: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> { return color(uv); }";
    const GROUND: &str = "fn ground(offset: vec2f) -> vec4f { return vec4f(fract(offset * 1000.0), 0.0, 1.0); }";
    const SHADER_VERTEX: &str = "struct Vertex {
  @location(0) corner: vec3<f32>,
  @builtin(instance_index) instance_index: u32,
}
";
    const SHADER_LAYER: &str = "@vertex
fn vertex(v: Vertex) -> @builtin(position) vec4f {
  return isard_clip(v.corner);
}

@fragment
fn fragment() -> @location(0) vec4f {
  return isard_color(vec4f(1.0), 0u);
}";

    /// The number of a module: a new variant of `Shader` fails this match until it is given here and in `every`
    fn number(shader: &Shader) -> usize {
        match shader {
            Shader::StencilClear => 0,
            Shader::RasterCompose => 1,
            Shader::RasterMask => 2,
            Shader::Globe => 3,
            Shader::Space => 4,
            Shader::Atmosphere => 5,
            Shader::Effect(_) => 6,
            Shader::Lines => 7,
            Shader::Circles => 8,
            Shader::Fills => 9,
            Shader::Volumes => 10,
            Shader::Extrusions => 11,
            Shader::VectorFills => 12,
            Shader::VectorLines => 13,
            Shader::VectorCircles => 14,
            Shader::VectorBlocks => 15,
            Shader::VectorPixels => 16,
            Shader::VectorGround => 17,
            Shader::Network => 18,
            Shader::Heat => 19,
            Shader::Flow => 20,
            Shader::Symbols => 21,
            Shader::Ground { .. } => 22,
            Shader::PageGeometry { .. } => 23,
            Shader::Scene => 24,
            Shader::ViewshedCompare => 25,
            Shader::ViewshedTint => 26,
            Shader::Outline => 27,
            Shader::Quads => 28,
            Shader::Projectors => 29,
            Shader::Panorama { .. } => 30,
            Shader::DepthCopy => 31,
            Shader::Tiles3d { .. } => 32,
            Shader::SplatsCompose => 33,
            Shader::Models => 34,
            Shader::Points => 35,
            Shader::Edl => 36,
            Shader::Custom => 37,
            Shader::CustomPick => 38,
            Shader::XrEye => 39,
            Shader::Mips => 40,
            Shader::Interned(_) => 41,
        }
    }

    /// The modules `number` knows
    const MODULES: usize = 42;

    /// Every module
    fn every() -> Vec<Shader<'static>> {
        vec![
            Shader::StencilClear,
            Shader::RasterCompose,
            Shader::RasterMask,
            Shader::Globe,
            Shader::Space,
            Shader::Atmosphere,
            Shader::Effect(EFFECT),
            Shader::Lines,
            Shader::Circles,
            Shader::Fills,
            Shader::Volumes,
            Shader::Extrusions,
            Shader::VectorFills,
            Shader::VectorLines,
            Shader::VectorCircles,
            Shader::VectorBlocks,
            Shader::VectorPixels,
            Shader::VectorGround,
            Shader::Network,
            Shader::Heat,
            Shader::Flow,
            Shader::Symbols,
            Shader::Ground {
                inputs: "",
                circumference: 40_075_016.686,
                code: GROUND,
            },
            Shader::PageGeometry {
                vertex: SHADER_VERTEX,
                inputs: "",
                code: SHADER_LAYER,
            },
            Shader::Scene,
            Shader::ViewshedCompare,
            Shader::ViewshedTint,
            Shader::Outline,
            Shader::Quads,
            Shader::Projectors,
            Shader::Panorama {
                cameras: isard_core::imagery::panorama::CAMERAS,
            },
            Shader::DepthCopy,
            Shader::Tiles3d { projected: true },
            Shader::Tiles3d { projected: false },
            Shader::SplatsCompose,
            Shader::Models,
            Shader::Points,
            Shader::Edl,
            Shader::Custom,
            Shader::CustomPick,
            Shader::XrEye,
            Shader::Mips,
            // A custom material's module: the shader layer's, whole
            Shader::Interned(Box::leak(
                Shader::PageGeometry {
                    vertex: SHADER_VERTEX,
                    inputs: "",
                    code: SHADER_LAYER,
                }
                .source()
                .into_boxed_str(),
            )),
        ]
    }

    #[test]
    fn every_module_is_listed() {
        let numbers: std::collections::BTreeSet<usize> = every().iter().map(number).collect();

        assert_eq!(numbers.len(), MODULES, "a module missing from `every`");
    }

    #[test]
    fn every_module_translates() {
        let failures: Vec<String> = every()
            .iter()
            .filter_map(|shader| translate(shader, &[]).err().map(|e| format!("{}: {e}", shader.label())))
            .collect();

        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }

    #[test]
    fn the_extrusions_resources_are_numbered_by_kind() {
        let extrusions = translate(&Shader::Extrusions, &[]).expect("translated");

        // The view's uniforms first
        assert_eq!(extrusions.slots.get(&(0, 0)), Some(&Slot::Buffer(0)));
        assert!(extrusions.entry_point("vertex").is_some());
        assert!(
            extrusions
                .slots
                .values()
                .all(|slot| !matches!(slot, Slot::Buffer(i) if *i >= vertex_buffer(3)))
        );
    }

    /// Each module compiled by the system's Metal device, where it has one
    #[cfg(target_vendor = "apple")]
    #[test]
    fn every_module_compiles_on_metal() {
        let Some(device) = crate::device::Device::new() else {
            eprintln!("no Metal device: not compiled");
            return;
        };
        let failures: Vec<String> = every()
            .iter()
            .filter_map(|shader| {
                translate(shader, &[])
                    .and_then(|translated| device.library(&translated.source).map(drop))
                    .err()
                    .map(|e| format!("{}: {e}", shader.label()))
            })
            .collect();

        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}
