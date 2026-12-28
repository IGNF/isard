//! Every WGSL module of the engine (`shaders::Shader`), as both backends take it: parsed and validated by naga (the
//! version wgpu uses) as WebGPU takes it, and translated to the Metal Shading Language (`isard_rhi::metal::shaders`),
//! then compiled by the system's Metal device where it has one. The modules taking a page's WGSL (effects, ground and
//! shader layers) with a page's code of the examples' kind. No GPU needed but for the last.

use isard_graphic_engine::renderer::custom::SAMPLERS;
use isard_graphic_engine::shaders::Shader;
use isard_graphic_engine::shaders::inputs::UniformLayout;
use isard_rhi::metal::shaders::{Slot, translate, vertex_buffer};
use naga::valid::{ValidationFlags, Validator};

/// A page's effect (`addEffect`): the scene darkened far from the camera
const EFFECT: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color(uv);
  return vec4<f32>(c.rgb * select(1.0, fx.values[0].x, distance_at(vec2<i32>(p)) > 1000.0), c.a);
}";

/// A page's ground layer (`addGround`): rings round a cursor, read in a texture
const GROUND: &str = "fn ground(offset: vec2f) -> vec4f {
  let d = length((offset - u.cursor) * ISARD_CIRCUMFERENCE);
  let t = textureSample(rings, isard_linear, fract(offset * 1000.0));
  return vec4f(t.rgb, fract(d / 500.0));
}";

/// A page's shader layer (`addShaderLayer`): columns of the `shader-layer` example
const SHADER_LAYER: &str = "struct Out {
  @builtin(position) position: vec4f,
  @location(0) height: f32,
  @location(1) @interpolate(flat) column: u32,
}

@vertex
fn vertex(v: Vertex) -> Out {
  return Out(isard_clip(vec3f(v.corner.xy * u.radius, v.corner.z * v.height)), v.height, v.instance_index);
}

@fragment
fn fragment(in: Out) -> @location(0) vec4f {
  return isard_color(vec4f(vec3f(in.height / u.tallest), 1.0), in.column);
}";

/// The vertex of that shader layer, as the custom material's `made` declares its attributes
const SHADER_VERTEX: &str = "struct Vertex {
  @location(0) corner: vec3<f32>,
  @location(1) height: f32,
  @builtin(vertex_index) vertex_index: u32,
  @builtin(instance_index) instance_index: u32,
}
";

/// The cameras of a panorama at most (`isard-layers::imagery::panorama::CAMERAS`)
const CAMERAS: usize = 8;

/// The number of a module (`Shader`'s variants, in their order): a new variant fails this match until it is given
/// here and in `every`
fn number(shader: &Shader) -> usize {
    match shader {
        Shader::StencilClear => 0,
        Shader::RasterCompose => 1,
        Shader::RasterMask => 2,
        Shader::Globe => 3,
        Shader::Space => 4,
        Shader::Atmosphere { .. } => 5,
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
        Shader::Network => 16,
        Shader::Heat => 17,
        Shader::Flow => 18,
        Shader::Symbols => 19,
        Shader::Ground { .. } => 20,
        Shader::PageGeometry { .. } => 21,
        Shader::Scene => 22,
        Shader::ViewshedCompare => 23,
        Shader::ViewshedTint => 24,
        Shader::ViewshedVolume => 41,
        Shader::Outline => 25,
        Shader::Quads => 26,
        Shader::Projectors => 27,
        Shader::Panorama { .. } => 28,
        Shader::DepthCopy => 29,
        Shader::Tiles3d { .. } => 30,
        Shader::SplatsCompose => 31,
        Shader::Models => 32,
        Shader::Points => 33,
        Shader::Edl => 34,
        Shader::Custom => 35,
        Shader::CustomPick => 36,
        Shader::XrEye => 37,
        Shader::Interned(_) => 38,
        Shader::ComposePage => 39,
        Shader::RasterReprojection => 40,
    }
}

/// The modules `number` knows
const MODULES: usize = 42;

/// The shader layer's module whole, as a custom material interns it (`crates/technique/graphic-engine/src/renderer/custom.rs`)
fn interned(inputs: &str) -> &'static str {
    Box::leak(
        Shader::PageGeometry {
            vertex: SHADER_VERTEX,
            inputs,
            code: SHADER_LAYER,
        }
        .source()
        .into_boxed_str(),
    )
}

/// The declarations of the page's inputs the ground and shader layers above read: its uniforms and a texture
fn inputs() -> String {
    let layout = UniformLayout::new(&[
        ("cursor".to_owned(), "vec2f".to_owned()),
        ("radius".to_owned(), "f32".to_owned()),
        ("tallest".to_owned(), "f32".to_owned()),
    ])
    .expect("a uniform layout");

    format!(
        "{}@group(2) @binding(2) var rings: texture_2d<f32>;\n@group(2) @binding({}) var isard_linear: sampler;\n@group(2) @binding({}) var isard_nearest: sampler;\n",
        layout.wgsl(2),
        SAMPLERS.0,
        SAMPLERS.1
    )
}

/// Every module, those taking a page's WGSL with the page's code above
fn every(inputs: &str) -> Vec<Shader<'_>> {
    vec![
        Shader::StencilClear,
        Shader::RasterCompose,
        Shader::RasterMask,
        Shader::ComposePage,
        Shader::Globe,
        Shader::Space,
        Shader::Atmosphere { field_of_view: 0.6435 },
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
        Shader::Network,
        Shader::Heat,
        Shader::Flow,
        Shader::Symbols,
        Shader::Ground {
            inputs,
            circumference: 40_075_016.686,
            code: GROUND,
        },
        Shader::PageGeometry {
            vertex: SHADER_VERTEX,
            inputs,
            code: SHADER_LAYER,
        },
        Shader::Scene,
        Shader::ViewshedCompare,
        Shader::ViewshedTint,
        Shader::ViewshedVolume,
        Shader::Outline,
        Shader::Quads,
        Shader::Projectors,
        Shader::Panorama { cameras: CAMERAS },
        Shader::DepthCopy,
        // The splats' sort and projection by compute, and the meshes' and points' module without them
        Shader::Tiles3d { projected: true },
        Shader::Tiles3d { projected: false },
        Shader::SplatsCompose,
        Shader::Models,
        Shader::Points,
        Shader::Edl,
        Shader::Custom,
        Shader::CustomPick,
        Shader::XrEye,
        Shader::RasterReprojection,
        // A custom material's module: the shader layer's, whole
        Shader::Interned(interned(inputs)),
    ]
}

/// A module parsed and validated with the capabilities wgpu gives a WebGPU device (every downlevel flag; the engine
/// asks for no shader feature)
fn validated(shader: &Shader) -> Result<(), String> {
    let source = shader.source();
    let module = naga::front::wgsl::parse_str(&source).map_err(|e| e.emit_to_string(&source))?;
    let capabilities = wgpu_naga_bridge::features_to_naga_capabilities(
        wgpu_types::Features::empty(),
        wgpu_types::DownlevelFlags::all(),
    );

    Validator::new(ValidationFlags::all(), capabilities)
        .validate(&module)
        .map(drop)
        .map_err(|e| e.emit_to_string(&source))
}

#[test]
fn every_module_is_listed() {
    let modules = every("");
    // The variants of one module (a panorama's cameras, 3D Tiles with their splats) share its number and its label
    let numbers: std::collections::BTreeSet<(usize, &str)> =
        modules.iter().map(|module| (number(module), module.label())).collect();
    let distinct: std::collections::BTreeSet<usize> = numbers.iter().map(|&(number, _)| number).collect();

    assert_eq!(distinct.len(), numbers.len(), "two modules of one number");
    assert_eq!(distinct.len(), MODULES, "a module missing from `every`");
}

#[test]
fn every_module_validates_as_webgpu_takes_it() {
    let inputs = inputs();
    let failures: Vec<String> = every(&inputs)
        .iter()
        .filter_map(|shader| validated(shader).err().map(|e| format!("{}: {e}", shader.label())))
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn every_module_translates_to_metal() {
    let inputs = inputs();
    let failures: Vec<String> = every(&inputs)
        .iter()
        .filter_map(|shader| {
            translate(&shader.source(), &[])
                .err()
                .map(|e| format!("{}: {e}", shader.label()))
        })
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn the_extrusions_resources_are_numbered_by_kind() {
    let extrusions = translate(&Shader::Extrusions.source(), &[]).expect("translated");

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
    let Some(device) = isard_rhi::metal::device::Device::new() else {
        eprintln!("no Metal device: not compiled");
        return;
    };
    let inputs = inputs();
    let failures: Vec<String> = every(&inputs)
        .iter()
        .filter_map(|shader| {
            translate(&shader.source(), &[])
                .and_then(|translated| device.library(&translated.source).map(drop))
                .err()
                .map(|e| format!("{}: {e}", shader.label()))
        })
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The pattern of `shader` in `shaders/reflected.rs`'s match; none for a module of a page's code (read at run time
/// from its description, or not through the draw lists)
fn pattern(shader: &Shader) -> Option<String> {
    let name = format!("{shader:?}");
    let variant: String = name.chars().take_while(char::is_ascii_alphanumeric).collect();

    match shader {
        Shader::Effect(_) | Shader::Ground { .. } | Shader::PageGeometry { .. } | Shader::Interned(_) => None,
        Shader::Tiles3d { projected } => Some(format!("Shader::Tiles3d {{ projected: {projected} }}")),
        Shader::Atmosphere { .. } | Shader::Panorama { .. } => Some(format!("Shader::{variant} {{ .. }}")),
        _ => Some(format!("Shader::{variant}")),
    }
}

/// `shaders/reflected.rs` as the modules declare their resources today
fn reflected_file() -> String {
    let modules = every("");
    let view = isard_rhi::reflect::reflect(&Shader::Lines.source()).expect("the lines' module read");
    let view_uniforms = view
        .resources
        .iter()
        .find_map(|&(group, at, binding)| match (group, at, binding) {
            (0, 0, isard_rhi::reflect::Binding::Uniforms(size)) => Some(size),
            _ => None,
        })
        .expect("the view at group 0, binding 0");
    let layer = isard_rhi::reflect::reflect(
        &Shader::PageGeometry {
            vertex: SHADER_VERTEX,
            inputs: &inputs(),
            code: SHADER_LAYER,
        }
        .source(),
    )
    .expect("the shader layer's module read");
    let layer_uniforms = layer
        .resources
        .iter()
        .find_map(|&(group, at, binding)| match (group, at, binding) {
            (1, 0, isard_rhi::reflect::Binding::Uniforms(size)) => Some(size),
            _ => None,
        })
        .expect("a shader layer's own uniforms at group 1, binding 0");
    // The engine's entry points in a shader layer's module (the page's code names `vertex` and `fragment`), and the
    // resources each reads
    let layer_entries: Vec<String> = layer
        .uses
        .iter()
        .filter(|(name, _)| name != "vertex" && name != "fragment")
        .map(|(name, used)| {
            let read: Vec<String> = layer
                .resources
                .iter()
                .zip(used)
                .filter(|(_, used)| **used)
                .map(|((group, at, _), _)| format!("({group}, {at})"))
                .collect();

            format!("({name:?}, &[{}])", read.join(", "))
        })
        .collect();
    // Modules declaring the same resources share an arm (`Pattern | Pattern`)
    let mut arms: Vec<(Vec<String>, String)> = Vec::new();

    for shader in &modules {
        let Some(pattern) = pattern(shader) else {
            continue;
        };
        let reflected = isard_rhi::reflect::reflect(&shader.source())
            .unwrap_or_else(|e| panic!("{} not read: {e}", shader.label()))
            .to_rust();

        match arms.iter_mut().find(|(_, made)| *made == reflected) {
            Some((patterns, _)) => patterns.push(pattern),
            None => arms.push((vec![pattern], reflected)),
        }
    }

    let arms: Vec<String> = arms
        .into_iter()
        .map(|(patterns, reflected)| format!("        {} => {reflected},", patterns.join(" | ")))
        .collect();

    format!(
        "//! What isard's modules declare (`isard_rhi::reflect`), read by naga when the code was written: the web's engine
//! ships no naga. Written by `ISARD_UPDATE=1 cargo test -p isard-graphic-engine --test shaders`, checked by the same
//! test without the variable; not edited by hand.

use super::Shader;
use isard_rhi::reflect::{{Binding, Dimension, Reflected, Sample, Sampling}};

/// The bytes of the view's uniforms (`shared/view.wgsl`), group 0 binding 0 of every module reading the view
pub const VIEW_UNIFORMS: u64 = {view_uniforms};

/// The bytes of a shader layer's own uniforms (its frame's: `SHADER_ISARD`), group 1 binding 0 of a custom
/// material's module
pub const LAYER_UNIFORMS: u64 = {layer_uniforms};

/// The engine's entry points in a custom material's module (its page's code names `vertex` and `fragment`), each with
/// the resources it reads (group, binding)
pub const LAYER_ENTRIES: &[(&str, &[(u32, u32)])] = &[{}];

/// What `shader` declares; none for a module of a page's code (an effect, a ground or shader layer, a custom material)
#[must_use]
#[expect(clippy::too_many_lines, reason = \"every module, one after the other\")]
pub fn reflected(shader: &Shader) -> Option<Reflected> {{
    Some(match shader {{
{}
        Shader::Effect(_) | Shader::Ground {{ .. }} | Shader::PageGeometry {{ .. }} | Shader::Interned(_) => return None,
    }})
}}
",
        layer_entries.join(", "),
        arms.join("\n")
    )
}

/// `rust` as `cargo fmt` writes it (the workspace's `rustfmt.toml`)
fn formatted(rust: &str) -> String {
    use std::io::Write;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut rustfmt = std::process::Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout", "--config-path"])
        .arg(&root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("rustfmt run");

    rustfmt
        .stdin
        .take()
        .expect("rustfmt's input")
        .write_all(rust.as_bytes())
        .expect("the file given to rustfmt");

    let out = rustfmt.wait_with_output().expect("rustfmt's output");

    assert!(out.status.success(), "rustfmt refused shaders/reflected.rs");
    String::from_utf8(out.stdout).expect("rustfmt's output in UTF-8")
}

#[test]
fn the_modules_resources_are_as_shaders_reflected_rs_says() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders/reflected.rs");
    let file = formatted(&reflected_file());

    if std::env::var_os("ISARD_UPDATE").is_some() {
        std::fs::write(&path, &file).expect("shaders/reflected.rs written");
    } else {
        let written = std::fs::read_to_string(&path).expect("shaders/reflected.rs read");

        assert!(
            written == file,
            "shaders/reflected.rs is not the modules' resources: ISARD_UPDATE=1 cargo test -p isard-graphic-engine --test shaders"
        );
    }
}

#[test]
fn a_custom_material_declares_what_naga_reads_of_its_module() {
    use isard_graphic_engine::renderer::custom::{
        CustomAttribute, CustomBlend, CustomMaterial, CustomTexture, CustomTopology, intern,
    };

    let attribute = |name: &str, size, instanced| CustomAttribute {
        name: name.to_owned(),
        size,
        instanced,
    };
    let texture = |name: &str, format, array| CustomTexture {
        name: name.to_owned(),
        format,
        array,
    };
    let custom = intern(CustomMaterial {
        code: SHADER_LAYER.to_owned(),
        uniforms: vec![
            ("cursor".to_owned(), "vec2f".to_owned()),
            ("radius".to_owned(), "f32".to_owned()),
            ("tallest".to_owned(), "f32".to_owned()),
        ],
        textures: vec![
            texture("rings", isard_rhi::memory::ArrayFormat::Rgba8, false),
            texture("ids", isard_rhi::memory::ArrayFormat::R32Uint, true),
        ],
        attributes: vec![attribute("corner", 3, false), attribute("height", 1, true)],
        topology: CustomTopology::Triangles,
        blend: CustomBlend::Opaque,
        solid: true,
        cull: true,
        pickable: true,
    })
    .expect("the shader layer's material");

    declares_what_naga_reads(custom.material());
}

/// The same of a ground layer's material, flat and in relief: the ground's own group and the layer's after it
#[test]
fn a_ground_material_declares_what_naga_reads_of_its_module() {
    use isard_graphic_engine::renderer::custom::{CustomTexture, GroundMaterial, intern_ground};

    for lifted in [false, true] {
        let ground = intern_ground(GroundMaterial {
            code: GROUND.to_owned(),
            uniforms: vec![("cursor".to_owned(), "vec2f".to_owned())],
            textures: vec![CustomTexture {
                name: "rings".to_owned(),
                format: isard_rhi::memory::ArrayFormat::Rgba8,
                array: false,
            }],
            circumference: 40_075_016.686,
            lifted,
        })
        .expect("the ground layer's material");

        declares_what_naga_reads(ground.material());
    }
}

/// `material`, a custom one, declares the resources naga reads of its module, each entry point reading no more than
/// declared
fn declares_what_naga_reads(material: isard_graphic_engine::renderer::draw::Material) {
    let declared = material.reflected();
    let read = isard_rhi::reflect::reflect(&material.shader().source()).expect("its module read");
    // Filterable as its format says, naga only where a linear sampler samples it: the same but for that
    let unfiltered = |reflected: &isard_rhi::reflect::Reflected| {
        let mut resources = reflected.resources.clone();

        resources.sort_by_key(|&(group, at, _)| (group, at));
        resources
            .into_iter()
            .map(|(group, at, binding)| match binding {
                isard_rhi::reflect::Binding::Texture(isard_rhi::reflect::Sample::Float { .. }, d) => (
                    group,
                    at,
                    isard_rhi::reflect::Binding::Texture(isard_rhi::reflect::Sample::Float { filterable: false }, d),
                ),
                other => (group, at, other),
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(unfiltered(&declared), unfiltered(&read));
    // Each entry point its steps name, read where naga reads it
    for (name, used) in &declared.uses {
        let (_, read_used) = read
            .uses
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("entry point {name} not in the module"));
        let by_binding = |reflected: &isard_rhi::reflect::Reflected, used: &[bool]| {
            reflected
                .resources
                .iter()
                .zip(used)
                .filter(|(_, used)| **used)
                .map(|((group, at, _), _)| (*group, *at))
                .collect::<Vec<_>>()
        };

        assert!(
            by_binding(&read, read_used)
                .iter()
                .all(|resource| by_binding(&declared, used).contains(resource)),
            "{name} reads a resource its declaration says it does not"
        );
    }
}

/// The backdrop's uniforms are of the bytes their module declares: a struct grown on one side only fails here, not in a
/// browser at its first draw
#[test]
fn the_backdrops_uniforms_are_of_their_modules_sizes() {
    use isard_graphic_engine::renderer::backdrop::uniforms_size;
    use isard_graphic_engine::renderer::draw::Material;

    for material in [Material::Atmosphere, Material::Space, Material::Globe] {
        let declared = isard_rhi::reflect::reflect(&material.shader().source()).expect("a backdrop's module read");
        let uniforms = isard_rhi::reflect::Binding::Uniforms(uniforms_size(material));

        assert!(declared.resources.contains(&(0, 0, uniforms)), "{material:?}");
    }
}

/// An application's code declaring a name of the engine's is refused with that name, whatever module takes it: the
/// guide lists them (`docs/layers/custom.md`)
#[test]
fn a_name_of_the_engine_declared_again_is_refused_by_name() {
    use isard_graphic_engine::renderer::custom::{GroundMaterial, intern_ground};

    let inputs = inputs();
    let ground = |code| Shader::Ground {
        inputs: &inputs,
        circumference: 1.0,
        code,
    };
    let layer = |code| Shader::PageGeometry {
        vertex: SHADER_VERTEX,
        inputs: &inputs,
        code,
    };
    let latitude = "fn latitude(y: f32) -> f32 { return y; }";

    for shader in [Shader::Effect(EFFECT), ground(GROUND), layer(SHADER_LAYER)] {
        assert_eq!(shader.check_names(), Ok(()), "{}", shader.label());
    }
    for shader in [Shader::Effect(latitude), ground(latitude), layer(latitude)] {
        let refused = shader.check_names().unwrap_err();

        assert!(refused.contains("`latitude`"), "{}: {refused}", shader.label());
    }
    // A plain name the engine's own helpers leave to the page
    assert_eq!(
        Shader::Effect(&format!("fn pack_depth(d: f32) -> f32 {{ return d; }}\n{EFFECT}")).check_names(),
        Ok(())
    );
    // One of its own inputs: the texture `rings`
    assert!(ground("const rings = 1;").check_names().is_err());

    let refused = intern_ground(GroundMaterial {
        code: latitude.to_owned(),
        uniforms: Vec::new(),
        textures: Vec::new(),
        circumference: 1.0,
        lifted: false,
    });

    assert!(refused.is_err_and(|error| error.contains("`latitude`")));
}

#[test]
fn the_guide_names_what_an_effect_cannot_declare_again() {
    let guide = include_str!("../../../../docs/layers/custom.md");
    let module = naga::front::wgsl::parse_str(&Shader::Effect(EFFECT).source()).unwrap();
    let types = module.types.iter().filter_map(|(_, of)| of.name.as_deref());
    let functions = module.functions.iter().filter_map(|(_, of)| of.name.as_deref());
    let globals = module.global_variables.iter().filter_map(|(_, of)| of.name.as_deref());
    let constants = module.constants.iter().filter_map(|(_, of)| of.name.as_deref());
    let missing: Vec<&str> = types
        .chain(functions)
        .chain(globals)
        .chain(constants)
        .filter(|name| *name != "effect" && !name.to_lowercase().starts_with("isard_"))
        .filter(|name| !guide.contains(&format!("`{name}`")) && !guide.contains(&format!("`{name}(")))
        .collect();

    assert!(missing.is_empty(), "not in docs/layers/custom.md: {missing:?}");
}
