//! The draw lists on wgpu: a layer's list (`isard_graphic_engine::renderer::draw::DrawList`, made by its `prepare`)
//! encoded into a pass of the frame by the renderer (`isard_graphic_engine::renderer::encode`), as on any backend;
//! each material's pipelines made on wgpu the first time it is drawn in a pass (`isard_rhi::wgpu::encode`)

use crate::layer::Encode;
use crate::render::Shared;
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Resources};
use isard_graphic_engine::renderer::encode::{Encoding, NodeViews, StencilUse, encode_list};
use isard_graphic_engine::renderer::graph::Drawn;
use isard_rhi::memory::Buffer;
use isard_rhi::wgpu::encode::WgpuPass;

/// What a list is encoded into: a pass of `size`, the frame's stencil kept between its layers (`StencilUse`) and the
/// pipeline clearing it (none: a pass whose layers never ask it clear)
pub struct Encoder<'a, 'p> {
    pub pass: &'a mut wgpu::RenderPass<'p>,
    pub stencil: &'a mut StencilUse,
    pub clear: Option<&'a wgpu::RenderPipeline>,
    pub size: (u32, u32),
}

/// Encodes `list` into `into` in `at` from the view of `encode` (`view`: another view's uniforms, a layer's in a
/// picking pass), its materials' pipelines made first
///
/// # Panics
///
/// When wgpu refuses a material's module (every module is validated by the tests: `render/shaders.rs`), or a pass
/// without a stencil to clear is asked to clear it
pub fn encode(into: Encoder<'_, '_>, (list, resources): (&DrawList, &dyn Resources), at: Pass, encode: &Encode) {
    encode_from(into, (list, resources), (at, encode.view_uniforms), encode);
}

/// The same from the view of `view`
///
/// # Panics
///
/// As `encode`
pub fn encode_from(
    Encoder {
        pass: render,
        stencil,
        clear,
        size,
    }: Encoder<'_, '_>,
    (list, resources): (&DrawList, &dyn Resources),
    (at, view): (Pass, &Buffer),
    encode: &Encode,
) {
    let shared = encode.shared;
    let samples = samples(shared, at);

    if !list.draws_in(at) {
        return;
    }
    make(shared, list, (at, samples), encode.clipped);

    let pipelines = shared.pipelines.borrow();
    let mut pass = WgpuPass::new(render, clear, (&shared.memory, &shared.backend), size);
    let encoding = Encoding {
        pipelines: &pipelines,
        samples,
        clipped: encode.clipped,
        view,
    };

    encode_list(&mut pass, stencil, (list, resources), (at, &encoding))
        .unwrap_or_else(|e| panic!("{material:?}: {e}", material = list.runs().next().map(|(m, _)| m)));
}

/// Encodes the parts of `node` (a node of the frame's graph, walked) into `into` from `views`, its materials'
/// pipelines made first
///
/// # Panics
///
/// As `encode`, or when a picking pass has more layers than views
pub fn encode_node<View>(
    Encoder {
        pass: render,
        clear,
        size,
        ..
    }: Encoder<'_, '_>,
    node: &Drawn<'_, View>,
    views: NodeViews<'_>,
    shared: &Shared,
) {
    let clipped = isard_graphic_engine::renderer::view::cuts(&node.clip);
    // One samples a pixel for the node: its passes are all on the frame or all off it
    let samples = node.parts.first().map_or(1, |part| samples(shared, part.pass));

    for part in &node.parts {
        for listed in &part.lists {
            make(shared, listed.list, (part.pass, samples), clipped);
        }
    }

    let pipelines = shared.pipelines.borrow();
    let mut pass = WgpuPass::new(render, clear, (&shared.memory, &shared.backend), size);

    isard_graphic_engine::renderer::encode::encode_node(&mut pass, node, views, (&pipelines, samples))
        .unwrap_or_else(|e| panic!("a node of the frame: {e}"));
}

/// The samples a pixel of a pass's attachments: the frame's in its own passes, one off it (a scene's depth, the
/// picking pass, a layer's targets)
const fn samples(shared: &Shared, pass: Pass) -> u32 {
    match pass {
        Pass::Color | Pass::Lights => shared.samples,
        Pass::Depth | Pass::Pick | Pass::Offscreen => 1,
    }
}

/// The pipelines of `list`'s materials in `at`, made unless made before
///
/// # Panics
///
/// When wgpu refuses a material's module
fn make(shared: &Shared, list: &DrawList, (at, samples): (Pass, u32), clipped: bool) {
    if !list.draws_in(at) {
        return;
    }
    for (material, _) in list.runs() {
        shared
            .pipelines
            .borrow_mut()
            .make(&shared.backend, (material, at), (samples, clipped))
            .unwrap_or_else(|e| panic!("{material:?}'s pipelines refused by wgpu: {e}"));
    }
}
