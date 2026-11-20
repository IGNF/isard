//! The groups of a draw's bindings on wgpu, made from their description (`isard_core::draw::Group`): each with its
//! layout, its slots' objects looked up in the GPU's memory, an empty slot bound to the engine's empty object of its
//! kind; kept by the memory while what they bind lives (`Memory::group`, by their own uniforms).

use crate::render::Shared;
use crate::render::draw::memory::{GroupKey, Objects};
use crate::render::layers::features::Features;
use crate::render::shared::overlay::Overlay;
use isard_core::draw::Group;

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

/// The key a group is kept by: its kind, its own uniforms, its other objects
fn key(kind: &'static str, group: &Group) -> GroupKey {
    GroupKey {
        kind,
        own: group.uniforms.id(),
        binds: group.objects,
    }
}

/// A group's uniforms (its binding 0)
fn uniforms<'a>(objects: &'a Objects, group: &Group) -> wgpu::BindGroupEntry<'a> {
    wgpu::BindGroupEntry {
        binding: 0,
        resource: objects.buffer(group.uniforms).as_entire_binding(),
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
            uniforms(objects, group),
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
            uniforms(objects, group),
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

/// An extrusion batch's group (3): its uniforms, the linked network's values, its anchors; None before the first
/// extrusion layer made the material's pipelines (and its layout)
pub fn blocks(shared: &Shared, group: &Group) -> Option<wgpu::BindGroup> {
    let layout = &shared.materials.blocks.get()?.layout;

    Some(shared.memory.group(key("extrusions", group), |objects| {
        let entries = [
            uniforms(objects, group),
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
