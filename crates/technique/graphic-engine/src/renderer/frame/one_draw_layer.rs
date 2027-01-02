//! What the tests of the walk draw: a layer of one draw, its targets off the frame if any, seen from a view never read.

use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Resources, Span};
use crate::renderer::graph::{Listed, Target};
use isard_rhi::memory::{Handle, Image};

/// A camera's view, never read by the walk
#[derive(Clone, Copy)]
pub(crate) struct View;

/// A layer of one draw of `material`, in `passes`, its targets off the frame `target` if any
pub(crate) struct Layer<'a> {
    pub(crate) list: DrawList,
    target: Option<&'a (Image, Image, Image)>,
}

impl<'a> Layer<'a> {
    pub(crate) fn new(material: Material, target: Option<&'a (Image, Image, Image)>) -> Self {
        let mut list = DrawList::default();

        list.clear(material.passes());
        list.push_spans(material, (Handle(0), Handle(0)), [Span::instances((0, 1), (0, 4))]);

        Self { list, target }
    }
}

impl Resources for Layer<'_> {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        None
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        None
    }

    fn offscreen(&self, _: &DrawList) -> Option<Target<'_>> {
        self.target.map(|(color, depth_packed, depth)| Target {
            colors: vec![color, depth_packed],
            depth: Some(depth),
            layer: 0,
            load_colors: false,
            viewport: None,
            clear_when_empty: false,
            keep_colors: true,
            depth_ops: isard_rhi::encode::DepthOps::default(),
            mips: &[],
        })
    }
}

/// A layer's list and what its handles name, as a scene takes them
pub(crate) fn listed<'a>(layer: &'a Layer<'a>) -> Listed<'a> {
    (&layer.list, layer as &dyn Resources).into()
}
