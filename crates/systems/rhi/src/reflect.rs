//! What a module's WGSL declares, read once: each resource with its group, its binding and what it holds, and which
//! entry points read it. A backend makes its groups' layouts from it (`wgpu::encode`).
//!
//! Reading the WGSL needs naga, too big to ship in the web's engine: the graphic engine's modules are read when the
//! code is written, into a file versioned with it (`isard-graphic-engine`'s `shaders/reflected.rs`, checked by its
//! tests), and naga reads a module at run time only with the `reflect` feature (the tests, the tools).
//!
//! Systems level: no GPU API, no layer.

/// The kind of a sampler, by what the module declares
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    /// Linear, between the mipmaps of an image that has some
    Linear,
    /// Of the nearest texel (`isard_nearest`)
    Nearest,
    /// Compared, nearer or as near (`sampler_comparison`: a depth map's)
    Comparison,
}

/// What a texture's texels are, as a module reads them
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    /// Floats
    Float {
        /// A linear sampler samples them
        filterable: bool,
    },
    /// Unsigned integers
    Uint,
    /// Signed integers
    Sint,
    /// A depth
    Depth,
}

/// The dimension of a texture as a module reads it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    /// A line of texels
    D1,
    /// An image
    D2,
    /// An array of images
    D2Array,
    /// A volume
    D3,
    /// A cube's six faces
    Cube,
    /// An array of cubes
    CubeArray,
}

/// What a binding holds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// The group's uniforms (binding 0), `size` bytes read from the draw's offset
    Uniforms(u64),
    /// Another uniform buffer: the group's object of the binding
    Uniform,
    /// A storage buffer, written when not `read_only`
    Storage {
        /// The module only reads it
        read_only: bool,
    },
    /// A texture of the binding's kind, the group's object or an empty one
    Texture(Sample, Dimension),
    /// A sampler of the backend's
    Sampler(Sampling),
}

/// A module's resources: each with its group, its binding and what it holds; which each entry point reads
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reflected {
    /// Its group, its binding and what it holds
    pub resources: Vec<(u32, u32, Binding)>,
    /// By entry point's name, whether it reads each resource (in the order of `resources`)
    pub uses: Vec<(String, Vec<bool>)>,
}

impl Reflected {
    /// The Rust expression that makes it again, as the versioned file of the graphic engine's modules writes it
    #[cfg(feature = "reflect")]
    #[must_use]
    pub fn to_rust(&self) -> String {
        let resources: Vec<String> = self
            .resources
            .iter()
            .map(|(group, at, binding)| format!("({group}, {at}, {})", binding_to_rust(*binding)))
            .collect();
        let uses: Vec<String> = self
            .uses
            .iter()
            .map(|(name, used)| format!("({name:?}.to_owned(), vec!{used:?})"))
            .collect();

        format!(
            "Reflected {{\n        resources: vec![\n            {}\n        ],\n        uses: vec![\n            {}\n        ],\n    }}",
            resources.join(",\n            "),
            uses.join(",\n            ")
        )
    }
}

/// `binding` as a Rust expression, its enums' paths short (`Binding::`, `Sample::`, `Dimension::`, `Sampling::`)
#[cfg(feature = "reflect")]
fn binding_to_rust(binding: Binding) -> String {
    match binding {
        Binding::Uniforms(size) => format!("Binding::Uniforms({size})"),
        Binding::Uniform => "Binding::Uniform".to_owned(),
        Binding::Storage { read_only } => format!("Binding::Storage {{ read_only: {read_only} }}"),
        Binding::Texture(sample, dimension) => {
            let sample = match sample {
                Sample::Float { filterable } => format!("Sample::Float {{ filterable: {filterable} }}"),
                other => format!("Sample::{other:?}"),
            };

            format!("Binding::Texture({sample}, Dimension::{dimension:?})")
        }
        Binding::Sampler(sampling) => format!("Binding::Sampler(Sampling::{sampling:?})"),
    }
}

/// Reads `wgsl`'s resources with naga
///
/// # Errors
///
/// A module naga does not parse or validate, or a storage or external texture in a render module
#[cfg(feature = "reflect")]
pub fn reflect(wgsl: &str) -> Result<Reflected, String> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| e.emit_to_string(wgsl))?;
    // Which textures a sampler samples: its filtering asks them filterable
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::empty(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(wgsl))?;
    let sampled: Vec<(naga::Handle<naga::GlobalVariable>, naga::Handle<naga::GlobalVariable>)> =
        (0..module.entry_points.len())
            .flat_map(|i| {
                info.get_entry_point(i)
                    .sampling_set
                    .iter()
                    .map(|key| (key.image, key.sampler))
            })
            .collect();
    let sampling = |name: Option<&str>, comparison: bool| match (comparison, name) {
        (true, _) => Sampling::Comparison,
        (false, Some("isard_nearest")) => Sampling::Nearest,
        (false, _) => Sampling::Linear,
    };
    let mut resources = Vec::new();
    let mut handles = Vec::new();

    for (handle, global) in module.global_variables.iter() {
        let Some(at) = global.binding else {
            continue;
        };
        let binding = match (&module.types[global.ty].inner, global.space) {
            (naga::TypeInner::Sampler { comparison }, _) => {
                Binding::Sampler(sampling(global.name.as_deref(), *comparison))
            }
            (naga::TypeInner::Image { dim, arrayed, class }, _) => {
                let filtered = sampled.iter().any(|&(image, sampler)| {
                    let sampler_variable = &module.global_variables[sampler];

                    image == handle
                        && matches!(
                            module.types[sampler_variable.ty].inner,
                            naga::TypeInner::Sampler { comparison: false }
                        )
                        && sampling(sampler_variable.name.as_deref(), false) == Sampling::Linear
                });

                Binding::Texture(sample(*class, filtered)?, dimension(*dim, *arrayed))
            }
            (inner, naga::AddressSpace::Uniform) if at.binding == 0 => {
                Binding::Uniforms(u64::from(inner.size(module.to_ctx())))
            }
            (_, naga::AddressSpace::Storage { access }) => Binding::Storage {
                read_only: !access.contains(naga::StorageAccess::STORE),
            },
            _ => Binding::Uniform,
        };
        resources.push((at.group, at.binding, binding));
        handles.push(handle);
    }

    let uses = module
        .entry_points
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let info = info.get_entry_point(i);

            (
                entry.name.clone(),
                handles.iter().map(|&handle| !info[handle].is_empty()).collect(),
            )
        })
        .collect();

    Ok(Reflected { resources, uses })
}

/// What the texels of a texture of `class` are, filterable when `filtered`
#[cfg(any(feature = "reflect", feature = "metal"))]
pub(crate) fn sample(class: naga::ImageClass, filtered: bool) -> Result<Sample, String> {
    Ok(match class {
        naga::ImageClass::Sampled { kind, .. } => match kind {
            naga::ScalarKind::Uint => Sample::Uint,
            naga::ScalarKind::Sint => Sample::Sint,
            _ => Sample::Float { filterable: filtered },
        },
        naga::ImageClass::Depth { .. } => Sample::Depth,
        naga::ImageClass::Storage { .. } | naga::ImageClass::External => {
            return Err("a storage or external texture in a render module".to_owned());
        }
    })
}

/// The dimension of a texture of `dim`, an array of them when `arrayed`
#[cfg(any(feature = "reflect", feature = "metal"))]
pub(crate) const fn dimension(dim: naga::ImageDimension, arrayed: bool) -> Dimension {
    match (dim, arrayed) {
        (naga::ImageDimension::D1, _) => Dimension::D1,
        (naga::ImageDimension::D2, false) => Dimension::D2,
        (naga::ImageDimension::D2, true) => Dimension::D2Array,
        (naga::ImageDimension::D3, _) => Dimension::D3,
        (naga::ImageDimension::Cube, false) => Dimension::Cube,
        (naga::ImageDimension::Cube, true) => Dimension::CubeArray,
    }
}

#[cfg(all(test, feature = "reflect"))]
mod tests {
    use super::*;

    #[test]
    fn a_module_s_resources_are_read_from_its_wgsl() {
        let reflected = reflect(
            "struct View { m: mat4x4<f32>, k: vec4<f32> }
            @group(0) @binding(0) var<uniform> view: View;
            @group(1) @binding(1) var pool: texture_2d_array<f32>;
            @group(1) @binding(2) var table: texture_2d<u32>;
            @group(1) @binding(3) var heights: texture_2d<f32>;
            @group(1) @binding(4) var linear: sampler;
            @group(2) @binding(1) var isard_nearest: sampler;
            @vertex fn vertex() -> @builtin(position) vec4<f32> {
                return view.k + vec4<f32>(textureLoad(heights, vec2<u32>(0u), 0).x + f32(textureLoad(table, vec2<u32>(0u), 0).x));
            }
            @fragment fn fragment() -> @location(0) vec4<f32> {
                return textureSample(pool, linear, vec2<f32>(0.5), 0);
            }",
        )
        .unwrap();
        let float = |filterable| Sample::Float { filterable };

        assert_eq!(
            reflected.resources,
            [
                (0, 0, Binding::Uniforms(80)),
                (1, 1, Binding::Texture(float(true), Dimension::D2Array)),
                (1, 2, Binding::Texture(Sample::Uint, Dimension::D2)),
                (1, 3, Binding::Texture(float(false), Dimension::D2)),
                (1, 4, Binding::Sampler(Sampling::Linear)),
                (2, 1, Binding::Sampler(Sampling::Nearest)),
            ]
        );
        // The vertex reads the view and two tables, the fragment the pool and its sampler; none the nearest sampler
        assert_eq!(
            reflected.uses[0],
            ("vertex".to_owned(), vec![true, false, true, true, false, false])
        );
        assert_eq!(
            reflected.uses[1],
            ("fragment".to_owned(), vec![false, true, false, false, true, false])
        );
    }
}
