//! The nodes and the parts a frame draws for the analyses and the images in the scene, besides the layers
//! (`frame::walk` puts them in the graph's order): the solid scene's depth from an observer, a projector or a probe,
//! the observers' comparisons, what is laid over the frame, the camera's depth copied small.

use super::{Lists, Scene, depth_target};
use crate::renderer::draw::Pass;
use crate::renderer::graph::{Drawn, Part, Target};
use crate::renderer::view::NO_CLIP;
use isard_rhi::memory::Image;

/// A node per depth of the solid scene drawn from a point (`depths`: a projector's, `SceneImages::depths`; a face of an
/// observer's cube, `SceneAnalyses::observer_depths`): the `solid` lists drawn from its view into its target, the scene
/// as it stands, the relief round those points first in place of the camera's (`SceneImages::observed_relief`); `name`
/// the graph's node's
pub(super) fn depths_from_points<'a, View>(
    scene: &Scene<'a, View>,
    solid: &Lists<'a>,
    name: &'static str,
    depths: &[(&'a View, Target<'a>)],
) -> Vec<Drawn<'a, View>> {
    let lists: Lists<'a> = match scene.images.observed_relief {
        Some(relief) => {
            let layers = solid
                .iter()
                .copied()
                .filter(|listed| !std::ptr::addr_eq(listed.resources, relief.resources));

            std::iter::once(relief).chain(layers).collect()
        }
        None => solid.clone(),
    };

    depths
        .iter()
        .map(|&(view, ref target)| Drawn {
            view,
            off_camera: true,
            clip: NO_CLIP,
            target: Some(target.clone()),
            parts: vec![Part {
                node: name,
                pass: Pass::Depth,
                lists: lists.clone(),
                copies: &[],
            }],
        })
        .collect()
}

/// The viewshed's nodes before the frame, the observers in turn: the solid scene's depth from the six faces of an
/// observer's cube (`depths_from_points`), then its comparison with the camera's depth, drawn from the camera into its
/// own target; `name` the graph's node's
pub(super) fn observers<'a, View>(
    scene: &Scene<'a, View>,
    solid: &Lists<'a>,
    name: &'static str,
) -> Vec<Drawn<'a, View>> {
    let analyses = &scene.analyses;
    let faces = depths_from_points(scene, solid, name, &analyses.observer_depths);
    let mut nodes = Vec::with_capacity(faces.len() + analyses.comparisons.len());
    let mut faces = faces.into_iter();

    for &comparison in &analyses.comparisons {
        nodes.extend(faces.by_ref().take(6));
        nodes.extend(comparison.resources.offscreen(comparison.list).map(|target| Drawn {
            view: scene.view,
            off_camera: false,
            clip: NO_CLIP,
            target: Some(target),
            parts: vec![Part {
                node: name,
                pass: Pass::Offscreen,
                lists: vec![comparison],
                copies: &[],
            }],
        }));
    }

    nodes
}

/// The parts laid over the frame: the images on quads, the outlines, the panoramas' images, the projectors', the
/// viewshed's tint, in this order; none when all are empty; `name` the graph's node's
pub(super) fn overlays<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Vec<Part<'a, View>> {
    let images = &scene.images;
    let parts = [
        &images.quads,
        &scene.analyses.outlines,
        &images.panoramas,
        &images.projected,
        &scene.analyses.tints,
    ];

    if parts.iter().all(|lists| lists.is_empty()) {
        return Vec::new();
    }

    parts
        .into_iter()
        .map(|lists| Part {
            node: name,
            pass: Pass::Color,
            lists: lists.clone(),
            copies: &[],
        })
        .collect()
}

/// The solid surfaces of `lists` (those drawing a depth) seen from `view`, their depth packed into `target` (a color
/// and its depth: `TargetFormat::Packed`, `TargetFormat::Depth`): a probe's, its view off the
/// camera's; `name` the node it is drawn as
#[must_use]
pub fn depth_node<'a, View>(
    view: &'a View,
    target: (&'a Image, &'a Image),
    lists: Lists<'a>,
    name: &'static str,
) -> Drawn<'a, View> {
    Drawn {
        view,
        off_camera: true,
        clip: NO_CLIP,
        target: Some(depth_target(target)),
        parts: vec![Part {
            node: name,
            pass: Pass::Depth,
            lists: lists.into_iter().filter(|l| l.list.draws_in(Pass::Depth)).collect(),
            copies: &[],
        }],
    }
}

/// The camera's depth copied small (`depth_copy`), while a frame copies it; `name` the graph's node's
pub(super) fn depth_copy<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Option<Drawn<'a, View>> {
    let copy = scene.depth_copy?;

    Some(Drawn {
        view: scene.view,
        off_camera: false,
        clip: scene.clip,
        target: Some(copy.resources.offscreen(copy.list)?),
        parts: vec![Part {
            node: name,
            pass: Pass::Offscreen,
            lists: vec![copy],
            copies: &[],
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::draw::{DrawList, Material, Resources};
    use crate::renderer::frame::one_draw_layer::{Layer, View, listed};
    use crate::renderer::frame::{SceneAnalyses, SceneImages, Targets, walk};
    use isard_rhi::memory::{Gpu, Numbers, TargetFormat};

    #[test]
    fn an_observers_faces_before_the_projectors_depths_and_the_outlines_after_the_quads() {
        let gpu = Numbers::default();
        let made = |format| gpu.target(format, (8, 8)).expect("a target");
        let (packed, depth) = (made(TargetFormat::Packed), made(TargetFormat::Depth));
        let cube = gpu
            .target_layers(TargetFormat::Packed, (8, 8), 6, false)
            .expect("a cube");
        let solid = Layer::new(Material::Points { lit: false }, None);
        let quad = Layer::new(Material::Quad, None);
        let outline = Layer::new(Material::Outline { faint: false }, None);
        let accumulation = (
            made(TargetFormat::Colors),
            made(TargetFormat::Colors),
            made(TargetFormat::Depth),
        );
        let compared = Layer::new(Material::ViewshedCompare, Some(&accumulation));

        let view = View;
        let (face, projector) = (View, View);
        let scene = Scene {
            layers: vec![(&solid.list, &solid as &dyn Resources).into()],
            images: SceneImages {
                depths: vec![(&projector, depth_target((&packed, &depth)))],
                quads: vec![(&quad.list, &quad as &dyn Resources).into()],
                ..SceneImages::default()
            },
            analyses: SceneAnalyses {
                observer_depths: vec![(
                    &face,
                    Target {
                        layer: 3,
                        ..depth_target((&cube, &depth))
                    },
                )],
                comparisons: vec![(&compared.list, &compared as &dyn Resources).into()],
                outlines: vec![(&outline.list, &outline as &dyn Resources).into()],
                ..SceneAnalyses::default()
            },
            ..Scene::of(&view)
        };
        let targets = Targets::default();
        let nodes = walk(&scene, &targets);
        let node_from = |from: &View| {
            nodes
                .iter()
                .position(|n| std::ptr::eq(n.view, std::ptr::from_ref(from)))
                .expect("a depth from that point")
        };
        let frame = nodes.iter().find(|n| n.target.is_none()).expect("the frame");
        let laid: Vec<usize> = frame.parts[1..].iter().map(|p| p.lists.len()).collect();

        assert!(node_from(&face) < node_from(&projector), "the observers' faces first");
        assert_eq!(nodes[node_from(&face)].target.as_ref().map(|t| t.layer), Some(3));
        assert_eq!(nodes[node_from(&face)].parts[0].node, "viewshed depths");
        // The quads', the outlines, the panoramas' (none), the projectors' (none), the viewshed's tint (none)
        assert_eq!(laid, [1, 1, 0, 0, 0]);
    }

    #[test]
    fn each_observers_comparison_follows_its_six_faces_and_the_tint_is_laid_last() {
        let gpu = Numbers::default();
        let made = |format| gpu.target(format, (8, 8)).expect("a target");
        let depth = made(TargetFormat::Depth);
        let accumulation = (
            made(TargetFormat::Colors),
            made(TargetFormat::Colors),
            made(TargetFormat::Depth),
        );
        let cube = gpu
            .target_layers(TargetFormat::Packed, (8, 8), 6, false)
            .expect("a cube");
        let solid = Layer::new(Material::Points { lit: false }, None);
        let compared = [
            Layer::new(Material::ViewshedCompare, Some(&accumulation)),
            Layer::new(Material::ViewshedCompare, Some(&accumulation)),
        ];
        let tint = Layer::new(Material::ViewshedTint, None);

        let (view, face) = (View, View);
        let scene = Scene {
            layers: vec![listed(&solid)],
            analyses: SceneAnalyses {
                observer_depths: (0..12).map(|_| (&face, depth_target((&cube, &depth)))).collect(),
                comparisons: compared.iter().map(listed).collect(),
                tints: vec![listed(&tint)],
                ..SceneAnalyses::default()
            },
            ..Scene::of(&view)
        };
        let targets = Targets::default();
        let nodes = walk(&scene, &targets);
        let before_the_frame: Vec<Pass> = nodes
            .iter()
            .take_while(|node| node.target.is_some())
            .map(|node| node.parts[0].pass)
            .collect();
        let observer = [[Pass::Depth; 6].as_slice(), &[Pass::Offscreen]].concat();
        let frame = nodes.iter().find(|n| n.target.is_none()).expect("the frame");
        let last = frame.parts.last().expect("the tint's part");

        assert_eq!(before_the_frame, [observer.clone(), observer].concat());
        assert_eq!(last.lists[0].list.draws()[0].material, Material::ViewshedTint);
    }

    #[test]
    fn the_images_in_the_scene_a_projectors_depth_before_the_frame_and_their_lists_over_it_in_order() {
        let gpu = Numbers::default();
        let made = |format| gpu.target(format, (8, 8)).expect("a target");
        let (packed, depth) = (made(TargetFormat::Packed), made(TargetFormat::Depth));
        let solid = Layer::new(Material::Points { lit: false }, None);
        let quad = Layer::new(Material::Quad, None);
        let projected = Layer::new(Material::Projector, None);

        let view = View;
        let from = View;
        let scene = Scene {
            layers: vec![(&solid.list, &solid as &dyn Resources).into()],
            images: SceneImages {
                depths: vec![(&from, depth_target((&packed, &depth)))],
                observed_relief: None,
                quads: vec![(&quad.list, &quad as &dyn Resources).into()],
                panoramas: Vec::new(),
                projected: vec![(&projected.list, &projected as &dyn Resources).into()],
            },
            ..Scene::of(&view)
        };
        let targets = Targets::default();
        let nodes = walk(&scene, &targets);
        let depth_of_projector = nodes
            .iter()
            .position(|n| std::ptr::eq(n.view, std::ptr::from_ref(&from)))
            .expect("the projector's depth");
        let at = nodes.iter().position(|n| n.target.is_none()).expect("the frame");
        let frame = &nodes[at];
        let images: Vec<usize> = frame.parts[1..].iter().map(|p| p.lists.len()).collect();

        assert!(depth_of_projector < at, "drawn before the frame");
        assert_eq!(nodes[depth_of_projector].parts[0].pass, Pass::Depth);
        assert!(nodes[depth_of_projector].off_camera);
        // The layers, then the quads', the outlines (none), the panoramas' (none), the projectors' and the viewshed's
        // tint (none)
        assert_eq!(frame.parts[0].lists.len(), 1);
        assert_eq!(images, [1, 0, 0, 1, 0]);
        assert!(frame.parts[1..].iter().all(|p| p.node == "overlays"));
    }

    #[test]
    fn a_projectors_depth_draws_the_relief_round_it_in_place_of_the_cameras() {
        let gpu = Numbers::default();
        let made = |format| gpu.target(format, (8, 8)).expect("a target");
        let (packed, depth) = (made(TargetFormat::Packed), made(TargetFormat::Depth));
        let relief = Layer::new(Material::Ground { lifted: true }, None);
        // Another layer's solid surfaces (drawing a depth as the relief does), its own resources
        let solid = Layer::new(Material::Ground { lifted: true }, None);
        let observed = Layer::new(Material::Ground { lifted: true }, None).list;

        let view = View;
        let from = View;
        let scene = Scene {
            layers: vec![
                (&relief.list, &relief as &dyn Resources).into(),
                (&solid.list, &solid as &dyn Resources).into(),
            ],
            images: SceneImages {
                depths: vec![(&from, depth_target((&packed, &depth)))],
                observed_relief: Some((&observed, &relief as &dyn Resources).into()),
                ..SceneImages::default()
            },
            ..Scene::of(&view)
        };
        let targets = Targets::default();
        let nodes = walk(&scene, &targets);
        let projector = nodes
            .iter()
            .find(|n| std::ptr::eq(n.view, std::ptr::from_ref(&from)))
            .expect("the projector's depth");
        let lists: Vec<*const DrawList> = projector.parts[0]
            .lists
            .iter()
            .map(|l| std::ptr::from_ref(l.list))
            .collect();

        // The relief round the projector first, then the layers; the camera's relief left out
        assert_eq!(lists, [std::ptr::from_ref(&observed), std::ptr::from_ref(&solid.list)]);
    }
}
