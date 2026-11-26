//! The groups of a draw's bindings on wgpu, made from their description (`isard_core::draw::Group`): each with its
//! layout, its slots' objects looked up in the GPU's memory, an empty slot bound to the engine's empty object of its
//! kind; kept by the memory while what they bind lives (`Memory::group`, by their own uniforms).

use crate::render::Shared;
use crate::render::draw::memory::{GroupKey, Objects};
use crate::render::layers::features::Features;
use crate::render::shared::overlay::Overlay;
use isard_core::draw::Group;
use isard_scene::cartography::vectors::SLOT;
use isard_scene::ground::GROUND_UNIFORMS;

/// A slot's texture view, or `empty` when the slot is empty or its object freed
fn view<'a>(objects: &'a Objects, group: &Group, slot: usize, empty: &'a wgpu::TextureView) -> &'a wgpu::TextureView {
    group.objects[slot]
        .and_then(|object| objects.view(object))
        .unwrap_or(empty)
}

/// A slot's texture view, which the material never leaves empty (a described group borrows the handles of what it
/// binds: they live)
fn table<'a>(objects: &'a Objects, group: &Group, slot: usize) -> &'a wgpu::TextureView {
    group.objects[slot]
        .and_then(|object| objects.view(object))
        .unwrap_or_else(|| unreachable!("a described group's tables are alive"))
}

/// A texture of a group
fn texture(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

/// The key a group is kept by: its kind, its uniforms, its other objects; kept by its uniforms (no other group binds
/// them)
fn key(kind: &'static str, group: &Group) -> GroupKey {
    match group.uniforms {
        Some(uniforms) => GroupKey {
            kind,
            own: uniforms.id(),
            owner: uniforms.object(),
            binds: group.objects,
        },
        // Tables alone: kept by its first
        None => GroupKey {
            kind,
            own: u32::MAX,
            owner: first_table(group),
            binds: group.objects,
        },
    }
}

/// A group's first table, which the material never leaves empty
fn first_table(group: &Group) -> isard_core::draw::gpu::Object {
    group.objects[0].unwrap_or_else(|| unreachable!("a described group's tables are alive"))
}

/// The same for a group whose uniforms others bind too (a slot of them read each): kept by its first table, its own
fn key_by_table(kind: &'static str, group: &Group) -> GroupKey {
    GroupKey {
        owner: first_table(group),
        ..key(kind, group)
    }
}

/// A group's uniforms (its binding 0): whole, or a window of `slot` bytes when it reads a slot of them (its offset
/// given per draw)
fn uniforms<'a>(objects: &'a Objects, group: &Group, slot: u64) -> wgpu::BindGroupEntry<'a> {
    let buffer = objects.buffer(
        group
            .uniforms
            .unwrap_or_else(|| unreachable!("a group binding uniforms is described with them")),
    );

    wgpu::BindGroupEntry {
        binding: 0,
        resource: match group.offset {
            Some(_) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: wgpu::BufferSize::new(slot),
            }),
            None => buffer.as_entire_binding(),
        },
    }
}

/// A group of `layout` binding `entries`
fn create(
    shared: &Shared,
    kind: &'static str,
    layout: &wgpu::BindGroupLayout,
    entries: &[wgpu::BindGroupEntry],
) -> wgpu::BindGroup {
    shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(kind),
        layout,
        entries,
    })
}

/// The overlay's group (1): the anchor, the relief's page table and pool, the draped raster's, and the sampler
pub fn overlay(shared: &Shared, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key("overlay", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, view(objects, group, 0, &shared.empty_page)),
            texture(2, view(objects, group, 1, &shared.empty_heights)),
            texture(3, view(objects, group, 2, &shared.empty_page)),
            texture(4, view(objects, group, 3, &shared.empty_pool)),
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ];

        create(shared, "overlay", &shared.overlay_layout, &entries)
    })
}

/// The features' group (2): their uniforms, their styles, values, visibility and ramp, and the ramp's sampler
pub fn features(shared: &Shared, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key("features", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
            texture(3, table(objects, group, 2)),
            texture(4, table(objects, group, 3)),
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ];

        create(shared, "features", &shared.features_layout, &entries)
    })
}

/// A vector tile's features' group (2): its sublayer's slot of the layer's feature uniforms, its styles, values,
/// visibility and ramp, the ramp's sampler, its line table
pub fn tile_features(shared: &Shared, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key_by_table("tile features", group), |objects| {
        let slot = size_of::<isard_scene::features::FeatureUniforms>() as u64;
        let entries = [
            uniforms(objects, group, slot),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
            texture(3, table(objects, group, 2)),
            texture(4, table(objects, group, 3)),
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
            texture(6, table(objects, group, 5)),
        ];

        create(shared, "tile features", &shared.tile_features_layout, &entries)
    })
}

/// A vector tile layer's group (3) for a slot of its sublayers' (`SLOT` bytes, read at the group's offset): what the
/// sublayer draws, the icon atlas, the relief's ground depth, the pixels' colors of its fill sublayers over the relief
/// (an empty array without); None before the first vector layer made their pipelines (and its layout)
pub fn vector_sublayers(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let (layout, no_pixels) = shared.vectors.get()?.sublayers();

    Some(shared.memory.group(key("vector sublayers", group), |objects| {
        let entries = [
            uniforms(objects, group, SLOT),
            texture(1, view(objects, group, 0, &shared.empty_icons)),
            texture(2, view(objects, group, 1, &shared.empty_icons)),
            texture(3, view(objects, group, 2, no_pixels)),
        ];

        create(shared, "vector sublayers", layout, &entries)
    }))
}

/// A vector layer's ground points' group (1: `Bindings::VectorGround`): their uniforms, the relief's ground from the
/// camera
pub fn vector_points(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = shared.vectors.get()?.points_layout();

    Some(shared.memory.group(key("vector ground points", group), |objects| {
        create(
            shared,
            "vector ground points",
            layout,
            &[uniforms(objects, group, 0), texture(1, table(objects, group, 0))],
        )
    }))
}

/// A vector tile's group (3) in the pass of a fill sublayer's pixels' colors over the relief: its uniforms, the
/// ground point under each pixel, its triangles and each square's range of them; None before the first vector layer
/// made its pipelines (and its layout)
pub fn vector_pixels(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = shared.vectors.get()?.pixels_layout();

    Some(shared.memory.group(key("vector pixels", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
            texture(3, table(objects, group, 2)),
        ];

        create(shared, "vector pixels", layout, &entries)
    }))
}

/// The ground's group (1) of a draw of the raster pass: its slot of the pass's uniforms (`SLOT` bytes, read at the
/// group's offset), the sampler, the pools of its stack's sources (the engine's empty one where it has none), the
/// relief's pool of altitudes (the empty one on flat ground); `layout` the pass's
pub fn ground(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key("ground", group), |objects| {
        let entries = [
            uniforms(objects, group, GROUND_UNIFORMS),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
            texture(2, view(objects, group, 1, &shared.empty_pool)),
            texture(3, view(objects, group, 2, &shared.empty_pool)),
            texture(4, view(objects, group, 3, &shared.empty_pool)),
            texture(5, view(objects, group, 4, &shared.empty_pool)),
            texture(6, view(objects, group, 5, &shared.empty_heights)),
        ];

        create(shared, "ground", layout, &entries)
    })
}

/// A group of its uniforms alone (`layout`'s binding 0): the backdrop's, each its own
pub fn own_uniforms(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key("uniforms", group), |objects| {
        create(shared, "uniforms", layout, &[uniforms(objects, group, 0)])
    })
}

/// A custom material's group (`Bindings::Custom`, at 1): the engine's uniforms, the layer's own (its first object, a
/// buffer; the engine's again where it has none: a layer whose WGSL declares none reads nothing there), the samplers,
/// its textures (its objects from the second), the samplers; none while a texture is missing
pub fn custom(
    shared: &Shared,
    (layout, samplers): (&wgpu::BindGroupLayout, &(wgpu::Sampler, wgpu::Sampler)),
    group: &Group,
) -> Option<wgpu::BindGroup> {
    let objects = shared.memory.objects();
    let textures: Option<Vec<_>> = group.objects[1..]
        .iter()
        .map_while(|object| *object)
        .map(|object| objects.view(object).map(|_| object))
        .collect();

    drop(objects);
    textures?;

    Some(shared.memory.group(key("custom", group), |objects| {
        let own = group.objects[0]
            .and_then(|object| objects.buffer_of(object))
            .unwrap_or_else(|| objects.buffer(group.uniforms.unwrap_or_else(|| unreachable!("isard's uniforms"))));
        let views: Vec<wgpu::BindGroupEntry> = group.objects[1..]
            .iter()
            .map_while(|object| *object)
            .zip(2..)
            .filter_map(|(object, binding)| Some(texture(binding, objects.view(object)?)))
            .collect();
        let entries: Vec<wgpu::BindGroupEntry> = [
            uniforms(objects, group, 0),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: own.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: isard_core::draw::custom::SAMPLERS.0,
                resource: wgpu::BindingResource::Sampler(&samplers.0),
            },
            wgpu::BindGroupEntry {
                binding: isard_core::draw::custom::SAMPLERS.1,
                resource: wgpu::BindingResource::Sampler(&samplers.1),
            },
        ]
        .into_iter()
        .chain(views)
        .collect();

        create(shared, "custom", layout, &entries)
    }))
}

/// The shadows' group (`Material::Shade`, at 0): their uniforms, the camera's depth in a color and `samplers`' first
/// (the nearest texel), the sun's map's depth and `samplers`' second (compared)
pub fn shade(
    shared: &Shared,
    layout: &wgpu::BindGroupLayout,
    group: &Group,
    samplers: (&wgpu::Sampler, &wgpu::Sampler),
) -> wgpu::BindGroup {
    shared.memory.group(key("shade", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, table(objects, group, 0)),
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(samplers.0),
            },
            texture(3, table(objects, group, 2)),
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(samplers.1),
            },
        ];

        create(shared, "shade", layout, &entries)
    })
}

/// A line layer's group (3): its uniforms and its line table; None before the first line layer made the material's
/// pipelines (and its layout)
pub fn lines(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.lines.get()?.layout;

    Some(shared.memory.group(key("lines", group), |objects| {
        let entries = [uniforms(objects, group, 0), texture(1, table(objects, group, 0))];

        create(shared, "lines", layout, &entries)
    }))
}

/// A fill layer's group (1): its uniforms, the relief's ground and each pixel's feature (stand-ins where empty), its
/// squares' heights, its triangles and each square's range of them; None before the first fill layer made the
/// material's pipelines (and its layout)
pub fn fills(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let (layout, (no_ground, no_features)) = shared.materials.fills.get()?.group();

    Some(shared.memory.group(key("fills", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, view(objects, group, 0, no_ground)),
            texture(2, view(objects, group, 1, no_features)),
            texture(3, table(objects, group, 2)),
            texture(4, table(objects, group, 3)),
            texture(5, table(objects, group, 4)),
        ];

        create(shared, "fills", layout, &entries)
    }))
}

/// A network's group (2): a pass's slot of its uniforms (its offset given per draw), the nodes' values, the edges'
/// nodes, costs and scales, the ramp and its sampler; None before the first network made the material's pipelines (and
/// its layout)
pub fn network(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.network.get()?.layout;

    Some(shared.memory.group(key("network", group), |objects| {
        let slot = size_of::<isard_scene::networks::network::NetworkUniforms>() as u64;
        let entries = [
            uniforms(objects, group, slot),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
            texture(3, table(objects, group, 2)),
            texture(4, table(objects, group, 3)),
            texture(5, table(objects, group, 4)),
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ];

        create(shared, "network", layout, &entries)
    }))
}

/// A model's primitive's group (2): its slot of the primitives' uniforms (a dynamic offset), the images' sampler, the
/// palette of its joints (a buffer); None before the first model layer made the material's pipelines (and its layout)
pub fn models(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.models.get()?;

    Some(shared.memory.group(key("models", group), |objects| {
        let palette = group.objects[1]
            .and_then(|object| objects.buffer_of(object))
            .unwrap_or_else(|| unreachable!("a model's palette is alive"));
        let entries = [
            uniforms(
                objects,
                group,
                size_of::<isard_scene::city::models::PrimitiveUniforms>() as u64,
            ),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: palette.as_entire_binding(),
            },
        ];

        create(shared, "models", &pipelines.layout, &entries)
    }))
}

/// A model's primitive's image (group 3, binding 1): its texture, else the pipelines' white texel. None before the
/// first model layer made the material's pipelines (and its layout)
pub fn model_image(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.models.get()?;

    if group.objects[0].is_none() {
        return Some(pipelines.white.clone());
    }

    Some(shared.memory.group(key("models image", group), |objects| {
        create(
            shared,
            "models image",
            &pipelines.image_layout,
            &[texture(1, view(objects, group, 0, &shared.empty_icons))],
        )
    }))
}

/// A symbol layer's group (2): its uniforms, its tables, the glyphs' atlas and the icons' (the empty ones without), their
/// sampler; None before the first symbol layer made the material's pipelines (and its layout)
pub fn symbols(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.symbols.get()?.layout;

    Some(shared.memory.group(key("symbols", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
            texture(3, table(objects, group, 2)),
            texture(4, table(objects, group, 3)),
            texture(5, view(objects, group, 4, &shared.empty_glyphs)),
            texture(6, view(objects, group, 5, &shared.empty_icons)),
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ];

        create(shared, "symbols", layout, &entries)
    }))
}

/// A symbol layer's group (3): the solid scene's depth from the camera (binding 1), its first object; without, the
/// pipelines' group of an empty image. None before the first symbol layer made the material's pipelines (and its
/// layout)
pub fn symbols_scene(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.symbols.get()?;

    if group.objects[0].is_none() {
        return Some(pipelines.no_scene.clone());
    }

    Some(shared.memory.group(
        GroupKey {
            owner: first_table(group),
            ..key("symbols scene depth", group)
        },
        |objects| {
            create(
                shared,
                "symbols scene depth",
                &pipelines.scene_layout,
                &[texture(1, view(objects, group, 0, &shared.empty_icons))],
            )
        },
    ))
}

/// A flow's group (2): its uniforms and its ring of trails; None before the first flow made the material's pipeline
/// (and its layout)
pub fn flow(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.flow.get()?.layout;

    Some(shared.memory.group(key("flow", group), |objects| {
        let entries = [uniforms(objects, group, 0), texture(1, table(objects, group, 0))];

        create(shared, "flow", layout, &entries)
    }))
}

/// A volume layer's group (3): its features' floors and ceilings (binding 1, no uniforms); None before the first
/// volume layer made the material's pipelines (and its layout)
pub fn volumes(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.volumes.get()?.layout;

    Some(shared.memory.group(key("volumes", group), |objects| {
        create(shared, "volumes", layout, &[texture(1, table(objects, group, 0))])
    }))
}

/// A circle layer's group (3): its uniforms; None before the first circle layer made the material's pipelines (and its
/// layout)
pub fn circles(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.circles.get()?.layout;

    Some(shared.memory.group(key("circles", group), |objects| {
        create(shared, "circles", layout, &[uniforms(objects, group, 0)])
    }))
}

/// An extrusion batch's group (3): its uniforms, the linked network's values, its anchors; None before the first
/// extrusion layer made the material's pipelines (and its layout)
pub fn blocks(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.blocks.get()?.layout;

    Some(shared.memory.group(key("extrusions", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
        ];

        create(shared, "extrusions", layout, &entries)
    }))
}

/// The wgpu group of a part of a layer that describes its own (`Overlay`, `Features`): made from its description, kept
/// by the memory while what it binds lives
pub trait Described {
    /// Its group
    fn group(&self, shared: &Shared) -> wgpu::BindGroup;
}

impl Described for Overlay {
    fn group(&self, shared: &Shared) -> wgpu::BindGroup {
        overlay(shared, &self.bindings())
    }
}

impl Described for Features {
    fn group(&self, shared: &Shared) -> wgpu::BindGroup {
        features(shared, &self.bindings())
    }
}

/// A 3D tile's layer group (1): its slot of the tiles' uniforms (a dynamic offset), the layer's uniforms, the draped
/// raster's pool (the empty one without), the sampler; None before the first 3D Tiles layer made the materials'
/// pipelines (and their layouts)
pub fn tiles3d_layer(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.tiles3d.get()?;

    Some(shared.memory.group(key("3d tiles", group), |objects| {
        let layer = group.objects[0]
            .and_then(|object| objects.buffer_of(object))
            .unwrap_or_else(|| unreachable!("a 3D Tiles layer's uniforms are alive"));
        let entries = [
            uniforms(objects, group, isard_scene::city::tiles3d::TILE_UNIFORMS),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: layer.as_entire_binding(),
            },
            texture(2, view(objects, group, 1, &shared.empty_pool)),
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
            },
        ];

        create(shared, "3d tiles", &pipelines.layer_layout, &entries)
    }))
}

/// A 3D tile's group (2): its features' colors (a transparent texel without) and its drape's page table (the empty
/// one without); the pipelines' own of a tile with neither
pub fn tiles3d_tile(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.tiles3d.get()?;
    // Kept by what it binds: its colors, else its page table
    let Some(owner) = group.objects.iter().copied().flatten().next() else {
        return Some(pipelines.no_tile.clone());
    };
    let key = GroupKey {
        owner,
        ..key_tables("3d tiles tile", group)
    };

    Some(shared.memory.group(key, |objects| {
        create(
            shared,
            "3d tiles tile",
            &pipelines.tile_layout,
            &[
                texture(1, view(objects, group, 0, &pipelines.no_colors)),
                texture(2, view(objects, group, 1, &shared.empty_page)),
            ],
        )
    }))
}

/// A 3D tile's primitive's image (group 3, binding 1): its texture, else the pipelines' white texel
pub fn tiles3d_image(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.tiles3d.get()?;

    if group.objects[0].is_none() {
        return Some(pipelines.white.clone());
    }

    Some(shared.memory.group(key("3d tiles image", group), |objects| {
        create(
            shared,
            "3d tiles image",
            &pipelines.image_layout,
            &[texture(1, view(objects, group, 0, &shared.empty_icons))],
        )
    }))
}

/// The key of a group of tables alone, its owner given by the caller (its first table may be empty)
fn key_tables(kind: &'static str, group: &Group) -> GroupKey {
    GroupKey {
        kind,
        own: u32::MAX,
        owner: isard_core::draw::gpu::Object::Table(u32::MAX),
        binds: group.objects,
    }
}

/// A 3D tile's splats' sort (group 2: its uniforms, the bins, each splat's bin, their order: bindings 3 to 6), kept by
/// its uniforms' buffer
#[cfg(not(feature = "webgl"))]
pub fn splats_sort(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let kernels = shared.materials.kernels.get()?;
    let owner = group.objects[2]?;

    Some(shared.memory.group(
        GroupKey {
            owner,
            ..key_tables("3d tiles splats sort", group)
        },
        |objects| {
            let buffer = |slot: usize, binding| {
                let buffer = group.objects[slot]
                    .and_then(|object| objects.buffer_of(object))
                    .unwrap_or_else(|| unreachable!("a splats' sort's buffers are alive"));

                wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                }
            };

            create(
                shared,
                "3d tiles splats sort",
                &kernels.sort_layout,
                &[buffer(2, 3), buffer(3, 4), buffer(4, 5), buffer(5, 6)],
            )
        },
    ))
}

/// A 3D tile's splats' projection (group 2: their order, those projected: bindings 7, 8), kept by their projection
#[cfg(not(feature = "webgl"))]
pub fn splats_projection(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let kernels = shared.materials.kernels.get()?;
    let owner = group.objects[7]?;

    Some(shared.memory.group(
        GroupKey {
            owner,
            ..key_tables("3d tiles splats projection", group)
        },
        |objects| {
            let buffer = |slot: usize, binding| {
                let buffer = group.objects[slot]
                    .and_then(|object| objects.buffer_of(object))
                    .unwrap_or_else(|| unreachable!("a splats' projection's buffers are alive"));

                wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                }
            };

            create(
                shared,
                "3d tiles splats projection",
                &kernels.projection_layout,
                &[buffer(6, 7), buffer(7, 8)],
            )
        },
    ))
}

/// A 3D tile's splats' data (group 3, binding 1: a table of `Rgba32Uint` texels, `layout`), kept by it
#[cfg(not(feature = "webgl"))]
pub fn splats_data(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key("3d tiles splats data", group), |objects| {
        create(
            shared,
            "3d tiles splats data",
            layout,
            &[texture(1, table(objects, group, 0))],
        )
    })
}

/// The scene's depth the splats drawn off the frame are hidden by (group 3, binding 2: `Bindings::SplatsAlone`, its
/// second table); none before the depth is there
#[cfg(not(feature = "webgl"))]
pub fn splats_depth(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> Option<wgpu::BindGroup> {
    let depth = group.objects[1]?;

    Some(
        shared
            .memory
            .group(key_of_tables("3d tiles splats scene depth", group, depth), |objects| {
                create(
                    shared,
                    "3d tiles splats scene depth",
                    layout,
                    &[texture(2, table(objects, group, 1))],
                )
            }),
    )
}

/// Their target laid over the frame (group 0, binding 1: `Bindings::SplatsCompose`)
#[cfg(not(feature = "webgl"))]
pub fn splats_laid(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> Option<wgpu::BindGroup> {
    group.objects.first().copied().flatten()?;

    Some(shared.memory.group(key("3d tiles splats laid over", group), |objects| {
        create(
            shared,
            "3d tiles splats laid over",
            layout,
            &[texture(1, table(objects, group, 0))],
        )
    }))
}

/// The key of a group of tables alone whose first is not its owner (`owner`)
#[cfg(not(feature = "webgl"))]
fn key_of_tables(kind: &'static str, group: &Group, owner: isard_core::draw::gpu::Object) -> GroupKey {
    GroupKey {
        kind,
        own: u32::MAX,
        owner,
        binds: group.objects,
    }
}

/// A network's heat map's group over the screen (0: `Bindings::Heat`): its pass's slot of uniforms (its offset given
/// per draw), the sampler, the source map
pub fn heat(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> wgpu::BindGroup {
    shared.memory.group(key("network heat", group), |objects| {
        create(
            shared,
            "network heat",
            layout,
            &[
                uniforms(objects, group, HEAT_UNIFORMS),
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shared.linear),
                },
                texture(2, table(objects, group, 1)),
            ],
        )
    })
}

/// The bytes of a heat pass's uniforms (`heat.wgsl`'s `Blur`)
const HEAT_UNIFORMS: u64 = 32;

/// A point cloud's node's group (1): its slot of the nodes' uniforms, the look's, the classes' palette, the ramp and
/// its sampler (`isard_scene::lidar::points::PointDraws::group`)
pub fn points(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.points.get()?;

    Some(shared.memory.group(key("points", group), |objects| {
        let look = group.objects[0]
            .and_then(|object| objects.buffer_of(object))
            .unwrap_or_else(|| unreachable!("a point cloud's look is alive"));
        let entries = [
            uniforms(objects, group, isard_scene::lidar::points::NODE_UNIFORMS),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: look.as_entire_binding(),
            },
            texture(2, table(objects, group, 1)),
            texture(3, table(objects, group, 2)),
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
            },
        ];

        create(shared, "points", &pipelines.layout, &entries)
    }))
}

/// The camera's depth copied, over the screen (0: `Bindings::DepthCopy`): the step's uniforms, the camera's depth
pub fn depth_copy(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.depth_copy.get()?;

    Some(shared.memory.group(key("depth copy", group), |objects| {
        let entries = [uniforms(objects, group, 0), texture(1, table(objects, group, 0))];

        create(shared, "depth copy", &pipelines.layout, &entries)
    }))
}

/// A point cloud's EDL's group (0, `Material::Edl`): its uniforms, its lit points' colors and depth packed (the layer's
/// targets, `isard_scene::lidar::points::PointDraws::edl_group`)
pub fn edl(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let pipelines = shared.materials.points.get()?;

    Some(shared.memory.group(key("edl", group), |objects| {
        let entries = [
            uniforms(objects, group, 0),
            texture(1, table(objects, group, 0)),
            texture(2, table(objects, group, 1)),
        ];

        create(shared, "edl", &pipelines.edl_layout, &entries)
    }))
}
