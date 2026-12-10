//! The WGSL modules on Metal: each translated to the Metal Shading Language by naga, from the same source wgpu takes
//! as it is (`isard-graphic-engine::shaders`). Each resource a module binds, `@group(g) @binding(b)`, is
//! given a slot of its kind's argument table (`Slot`), numbered in the order of the groups and bindings: the encoder
//! binds a group's objects at these slots. The vertex buffers take the buffer table from its top down
//! (`vertex_buffer`), past the resources.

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
    /// The invocations of a workgroup of each compute entry point, by its WGSL name: Metal is given them at each
    /// dispatch
    pub workgroup_sizes: BTreeMap<String, [u32; 3]>,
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

/// The module `wgsl` in MSL: parsed, validated, its overrides given `constants` (a material's: a model's `TEXTURED`) and
/// their defaults past them, each resource given its slot
///
/// # Errors
///
/// What naga says of a module it cannot parse, validate or translate, or one binding more buffers than Metal has
pub fn translate(wgsl: &str, constants: &[(&str, f64)]) -> Result<Translated, String> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| e.emit_to_string(wgsl))?;
    let info = Validator::new(ValidationFlags::all(), CAPABILITIES)
        .validate(&module)
        .map_err(|e| e.emit_to_string(wgsl))?;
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
    let workgroup_sizes = module
        .entry_points
        .iter()
        .filter(|entry| entry.stage == naga::ShaderStage::Compute)
        .map(|entry| (entry.name.clone(), entry.workgroup_size))
        .collect();

    Ok(Translated {
        source,
        entry_points,
        slots,
        sizes,
        textures,
        runtime_arrays: runtime_arrays(&module),
        workgroup_sizes,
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

    /// A module binding a uniform buffer, a texture and a sampler, read by a vertex buffer
    const MODULE: &str = "
@group(0) @binding(0) var<uniform> scale: vec4<f32>;
@group(1) @binding(1) var image: texture_2d<f32>;
@group(1) @binding(2) var linear: sampler;

@vertex
fn vertex(@location(0) p: vec2<f32>) -> @builtin(position) vec4<f32> {
  return vec4<f32>(p * scale.xy, 0.0, 1.0);
}

@fragment
fn fragment() -> @location(0) vec4<f32> {
  return textureSample(image, linear, vec2<f32>(0.5));
}";

    #[test]
    fn each_resource_is_given_a_slot_of_its_kind() {
        let translated = translate(MODULE, &[]).expect("translated");

        assert_eq!(translated.slots.get(&(0, 0)), Some(&Slot::Buffer(0)));
        assert_eq!(translated.slots.get(&(1, 1)), Some(&Slot::Texture(0)));
        assert_eq!(translated.slots.get(&(1, 2)), Some(&Slot::Sampler(0)));
        assert_eq!(translated.textures.get(&(1, 1)), Some(&TextureKind::Float));
        assert!(translated.entry_point("vertex").is_some());
        assert!(translated.entry_point("fragment").is_some());
    }

    #[test]
    fn a_module_that_does_not_parse_is_an_error() {
        let error = translate("fn broken(", &[]).expect_err("not WGSL");

        assert_ne!(error, "");
    }
}
