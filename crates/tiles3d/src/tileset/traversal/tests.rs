use super::super::tests::{sphere_tile, tileset, tree, view};
use super::*;
use isard_core::view::camera::Camera;
use isard_geodesy::body as geodesy;

#[test]
fn selections_kept_from_frame_to_frame_are_the_same() {
    let (tree, root) = tree();
    let (mut out, mut scratch) = (Selection::default(), Scratch::default());
    let ready = |i: usize| {
        if i.is_multiple_of(2) {
            Readiness::Pending
        } else {
            Readiness::Ready
        }
    };

    for zoom in [9.0, 16.0, 14.0, 16.0] {
        let fresh = select(&tree, root, &view(zoom), 16.0, &ready);

        select_into(
            &tree,
            root,
            &view(zoom),
            Refinement {
                max_error: 16.0,
                focus: None,
                flight: false,
            },
            &ready,
            &mut out,
            &mut scratch,
        );
        assert_eq!(
            (&out.draw, &out.backfill, &out.request, &out.prefetch, &out.visible),
            (
                &fresh.draw,
                &fresh.backfill,
                &fresh.request,
                &fresh.prefetch,
                &fresh.visible
            ),
            "{zoom}"
        );
    }
}

#[test]
fn a_focus_box_is_loaded_to_its_finest_tiles_from_afar() {
    let (tree, root) = tree();
    let far = view(9.0);
    // Where the root is, with room around it: the far view draws the root alone, the focus goes down to leaves
    let [lon, lat, height] = tree.nodes[root].geodetic.to_array();
    let focus = Focus {
        west: lon - 1.0,
        south: lat - 1.0,
        east: lon + 1.0,
        north: lat + 1.0,
        bottom: height - 1e4,
        top: height + 1e4,
    };
    let refinement = Refinement {
        max_error: 16.0,
        focus: Some(focus),
        flight: false,
    };
    let (mut out, mut scratch) = (Selection::default(), Scratch::default());

    select_into(
        &tree,
        root,
        &far,
        refinement,
        &|_| Readiness::Ready,
        &mut out,
        &mut scratch,
    );
    assert!(!out.draw.contains(&root) && !out.draw.is_empty(), "{out:?}");
    assert!(
        out.draw.iter().all(|&i| tree.nodes[i].children.is_empty()),
        "leaves only: {out:?}"
    );
    assert_eq!(out.focus_pending, 0);

    // The leaves still loading: counted, and asked for first
    select_into(
        &tree,
        root,
        &far,
        refinement,
        &|i| {
            if i == root {
                Readiness::Ready
            } else {
                Readiness::Pending
            }
        },
        &mut out,
        &mut scratch,
    );
    assert!(
        out.focus_pending > 0 && out.focus_pending == out.request.len(),
        "{out:?}"
    );

    // The camera still elsewhere (on its way): the box loaded all the same, nothing else
    let mut elsewhere = Camera::new(lon + 2.0, lat, 16.0);

    (elsewhere.width, elsewhere.height) = (1200.0, 800.0);
    select_into(
        &tree,
        root,
        &elsewhere.view(),
        refinement,
        &|_| Readiness::Ready,
        &mut out,
        &mut scratch,
    );
    assert!(
        !out.draw.is_empty() && out.draw.iter().all(|&i| tree.nodes[i].children.is_empty()),
        "{out:?}"
    );
    assert_eq!(
        select(&tree, root, &elsewhere.view(), 16.0, &|_| Readiness::Ready).draw,
        Vec::<usize>::new()
    );

    // Elsewhere: as without a focus
    let away = Refinement {
        max_error: 16.0,
        focus: Some(Focus {
            west: lon + 10.0,
            east: lon + 11.0,
            ..focus
        }),
        flight: false,
    };

    select_into(&tree, root, &far, away, &|_| Readiness::Ready, &mut out, &mut scratch);
    assert_eq!(out.draw, vec![root]);
}

#[test]
fn a_flat_tile_is_measured_by_its_box_not_its_sphere() {
    // A tile 2 km square and 20 m high, as a box, then as the sphere bounding it (1414 m): over it, the box is
    // farther than the sphere's surface, so its tile refines later, never sooner
    let c = geodesy::to_ecef(3.06, 50.63, 30.0);
    let [east, north, up] = geodesy::enu(3.06, 50.63);
    let (x, y, z) = (east * 1000.0, north * 1000.0, up * 10.0);
    let children = sphere_tile(3.06, 50.63, 100.0, 1.0, r#","content":{"uri":"child.b3dm"}"#);
    let rest =
        format!(r#""geometricError":4,"refine":"REPLACE","content":{{"uri":"root.b3dm"}},"children":[{children}]"#);
    let boxed = tileset(&format!(
        r#"{{"boundingVolume":{{"box":[{},{},{},{},{},{},{},{},{},{},{},{}]}},{rest}}}"#,
        c.x, c.y, c.z, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z
    ));
    let sphere = tileset(&format!(
        r#"{{"boundingVolume":{{"sphere":[{},{},{},{}]}},{rest}}}"#,
        c.x,
        c.y,
        c.z,
        (x + y + z).length()
    ));
    let refines = |tree: &Tree, zoom: f64| {
        let mut camera = Camera::new(3.06, 50.63, zoom);

        (camera.width, camera.height, camera.pitch) = (1200.0, 800.0, 60.0);
        select(tree, 0, &camera.view(), 16.0, &|_| Readiness::Ready).draw != vec![0]
    };
    let zooms: Vec<f64> = (0..40).map(|k| 12.0 + f64::from(k) * 0.1).collect();

    assert!(zooms.iter().all(|&z| !refines(&boxed, z) || refines(&sphere, z)));
    assert!(zooms.iter().any(|&z| refines(&sphere, z) && !refines(&boxed, z)));
    assert!(boxed.nodes[0].bounds.is_some() && sphere.nodes[0].bounds.is_none());
}

#[test]
fn a_flight_asks_only_what_nothing_covers() {
    // Close enough for the root to refine into its four children, still loading
    let (tree, root) = tree();
    let near = view(16.0);
    let asked = |flight: bool, root_ready: bool| {
        let ready = |i: usize| match i {
            0 if root_ready => Readiness::Ready,
            _ => Readiness::Pending,
        };
        let refinement = Refinement {
            max_error: 16.0,
            focus: None,
            flight,
        };
        let (mut out, mut scratch) = (Selection::default(), Scratch::default());

        select_into(&tree, root, &near, refinement, &ready, &mut out, &mut scratch);
        out.request
    };

    assert!(!asked(false, true).is_empty() && !asked(false, true).contains(&root));
    // In flight: the root ready covers its children, none asked; the root not ready, asked itself
    assert_eq!(asked(true, true), Vec::<usize>::new());
    assert!(asked(true, false).contains(&root));
}

#[test]
fn an_add_tile_leaves_out_the_children_where_it_meets_the_error() {
    // A tile of error 8 and two children of error 1, one under the camera, the other 2 km ahead of it. As REPLACE,
    // every child in view is asked once the tile refines; as ADD, a child is left out where the tile, seen from
    // there, is fine enough: the far one where the near one is still asked, both farther out
    let child = |dlat: f64, uri: &str| {
        sphere_tile(
            3.06,
            50.63 + dlat,
            100.0,
            1.0,
            &format!(r#","content":{{"uri":"{uri}"}}"#),
        )
    };
    let tree = |refine: &str| {
        let p = geodesy::to_ecef(3.06, 50.64, 30.0);

        tileset(&format!(
            r#"{{"boundingVolume":{{"sphere":[{},{},{},3000]}},"geometricError":8,"refine":"{refine}","content":{{"uri":"root.b3dm"}},"children":[{},{}]}}"#,
            p.x,
            p.y,
            p.z,
            child(0.0, "near.b3dm"),
            child(0.018, "far.b3dm"),
        ))
    };
    let (add, replace) = (tree("ADD"), tree("REPLACE"));
    let asked = |tree: &Tree, zoom: f64| {
        let mut camera = Camera::new(3.06, 50.63, zoom);

        (camera.width, camera.height, camera.pitch) = (1200.0, 800.0, 60.0);

        let ready = |i: usize| if i == 0 { Readiness::Ready } else { Readiness::Pending };
        let s = select(tree, 0, &camera.view(), 16.0, &ready);

        (s.request.contains(&1), s.request.contains(&2))
    };
    let zooms: Vec<_> = (0..60)
        .map(|k| 13.0 + f64::from(k) * 0.1)
        .map(|zoom| (asked(&add, zoom), asked(&replace, zoom)))
        .collect();

    assert!(
        zooms
            .iter()
            .all(|&((near, far), (near_r, far_r))| (near_r || !near) && (far_r || !far))
    );
    assert!(zooms.iter().any(|&((_, far), (_, far_r))| far_r && !far));
    assert!(zooms.iter().any(|&((near, _), _)| near));
}

#[test]
fn far_view_draws_the_root_only() {
    let (tree, root) = tree();
    let s = select(&tree, root, &view(9.0), 16.0, &|_| Readiness::Ready);

    assert_eq!(s.draw, vec![root]);
}

#[test]
fn close_view_refines_when_children_are_ready() {
    let (tree, root) = tree();
    let s = select(&tree, root, &view(16.0), 16.0, &|_| Readiness::Ready);

    assert!(
        !s.draw.contains(&root) && !s.draw.is_empty() && s.backfill.is_empty(),
        "{s:?}"
    );
}

#[test]
fn parent_stays_while_children_load() {
    let (tree, root) = tree();
    let s = select(&tree, root, &view(16.0), 16.0, &|i| {
        if i == root {
            Readiness::Ready
        } else {
            Readiness::Pending
        }
    });

    assert!(
        s.draw.is_empty() && s.backfill == vec![root],
        "no hole while the children load: {s:?}"
    );
    assert!(!s.request.is_empty() && !s.request.contains(&root));
    // The children being loaded count as visible: their downloads are not aborted
    assert!(s.request.iter().all(|r| s.visible.contains(r)));
}

#[test]
fn ready_children_show_while_their_parent_loads() {
    // The parent is not there yet and one child is slow: the others are drawn right away
    let (tree, root) = tree();
    let s = select(&tree, root, &view(16.0), 16.0, &|i| match i {
        0 | 1 => Readiness::Pending,
        _ => Readiness::Ready,
    });

    assert!(!s.draw.contains(&root) && s.draw.contains(&2), "{s:?}");
    assert!(s.request.contains(&root) && s.request.contains(&1));
}

#[test]
fn siblings_out_of_view_are_prefetched() {
    // Close above child 0 (south-west): some of its siblings are out of view but load anyway, apart from the
    // visible tiles
    let (tree, root) = tree();
    let mut c = Camera::new(3.05, 50.62, 18.0);

    c.width = 1200.0;
    c.height = 800.0;

    let view = c.view();
    let planes = frustum_planes(&view);
    let culled: Vec<usize> = tree.nodes[root]
        .children
        .iter()
        .copied()
        .filter(|&i| {
            let n = &tree.nodes[i];
            let center = view.ecef(n.center);
            let radius = n.radius * view.pixels_per_metre(geodesy::from_ecef(n.center).y);

            planes.iter().any(|p| p.truncate().dot(center) + p.w < -radius)
        })
        .collect();

    assert_ne!(culled, Vec::<usize>::new(), "some children must be out of view");

    let s = select(&tree, root, &view, 16.0, &|i| {
        if i == root {
            Readiness::Ready
        } else {
            Readiness::Pending
        }
    });

    assert!(
        culled.iter().all(|c| s.prefetch.contains(c) && !s.request.contains(c)),
        "{culled:?} {s:?}"
    );
    assert!(
        s.prefetch.iter().all(|r| s.visible.contains(r)),
        "their downloads are kept: {s:?}"
    );
}

#[test]
fn coarse_tiles_load_first() {
    let (tree, root) = tree();
    let s = select(&tree, root, &view(16.0), 16.0, &|_| Readiness::Pending);

    assert_eq!(s.request.first(), Some(&root));
}

#[test]
fn grafted_tilesets_are_always_traversed() {
    // The external tileset node (4) is empty once grafted; its own error is small, but its content is in the
    // grafted root, which must be drawn (else a hole)
    let (mut tree, root) = tree();
    let p = geodesy::to_ecef(3.07, 50.64, 30.0);
    let sub = format!(
        r#"{{"asset":{{"version":"1.0"}},"geometricError":2,"root":{{"boundingVolume":{{"sphere":[{},{},{},800]}},"geometricError":1,"content":{{"uri":"x.b3dm"}}}}}}"#,
        p.x, p.y, p.z
    );
    let grafted = tree
        .add(sub.as_bytes(), "https://example.org/mesh/sub/tileset.json", Some(4))
        .unwrap();
    let s = select(&tree, root, &view(16.0), 16.0, &|i| {
        if i == 4 { Readiness::Empty } else { Readiness::Ready }
    });

    assert!(s.draw.contains(&grafted), "{s:?}");
}

#[test]
fn empty_grouping_tiles_keep_their_error() {
    // A grouping tile without content over a tile of the finest level (as Bâtiments 3D's): far away, its error is
    // small enough, and nothing is drawn rather than every tile up to the horizon
    let child = sphere_tile(3.06, 50.63, 800.0, 2.0, r#","content":{"uri":"a.glb"}"#);
    let tree = tileset(&sphere_tile(
        3.06,
        50.63,
        3000.0,
        2.0,
        &format!(r#","children":[{child}]"#),
    ));
    let ready = |i: usize| if i == 0 { Readiness::Empty } else { Readiness::Ready };
    let far = select(&tree, 0, &view(9.0), 16.0, &ready);
    let close = select(&tree, 0, &view(16.0), 16.0, &ready);

    assert!(far.draw.is_empty() && far.request.is_empty(), "{far:?}");
    assert_eq!(close.draw, vec![1]);
}

#[test]
fn a_failed_child_keeps_its_parent() {
    let (tree, root) = tree();
    let s = select(&tree, root, &view(16.0), 16.0, &|i| {
        if i == 2 {
            Readiness::Unavailable
        } else {
            Readiness::Ready
        }
    });

    // The ready children show, the parent fills the area of the failed one rather than a hole
    assert_eq!(s.backfill, vec![root], "{s:?}");
    assert!(
        s.draw.contains(&1) && s.draw.contains(&3) && !s.draw.contains(&root),
        "{s:?}"
    );
}

#[test]
fn tiles_out_of_view_are_culled() {
    let (tree, root) = tree();
    let mut c = Camera::new(3.06, 50.63, 16.0);

    c.width = 1200.0;
    c.height = 800.0;
    // 0.5° away: nothing of the tileset in view
    c.center = isard_core::view::camera::mercator(3.56, 50.63);

    let s = select(&tree, root, &c.view(), 16.0, &|_| Readiness::Ready);

    assert!(s.draw.is_empty() && s.visible.is_empty());
}

#[test]
fn add_refinement_draws_the_parent_with_its_children() {
    let child = sphere_tile(3.06, 50.63, 800.0, 2.0, r#","content":{"uri":"a.glb"}"#);
    let root = sphere_tile(
        3.06,
        50.63,
        3000.0,
        64.0,
        &format!(r#","refine":"ADD","content":{{"uri":"r.glb"}},"children":[{child}]"#),
    );
    let tree = tileset(&root);

    assert!(!tree.nodes[0].replace && !tree.nodes[1].replace, "children inherit ADD");

    let s = select(&tree, 0, &view(16.0), 16.0, &|_| Readiness::Ready);

    assert_eq!(s.draw, vec![0, 1]);
    assert_eq!(s.backfill, Vec::<usize>::new());
}

#[test]
fn several_contents_load_and_draw_together() {
    let root = sphere_tile(
        3.06,
        50.63,
        3000.0,
        64.0,
        r#","contents":[{"uri":"a.glb"},{"uri":"b.b3dm"},{"uri":"c.vctr"}]"#,
    );
    let tree = tileset(&root);

    assert_eq!(tree.nodes.len(), 3);
    assert_eq!(
        tree.nodes[0].content,
        Content::Mesh("https://example.org/t/a.glb".into())
    );
    assert_eq!(tree.nodes[0].companions, [1, 2]);
    assert_eq!(
        tree.nodes[1].content,
        Content::Mesh("https://example.org/t/b.b3dm".into())
    );
    assert_eq!(tree.nodes[2].content, Content::Unsupported);

    // Both meshes requested; drawn only once both are ready (the vector tile, unsupported, stays empty)
    let pending = |i: usize| if i == 2 { Readiness::Empty } else { Readiness::Pending };
    let s = select(&tree, 0, &view(16.0), 16.0, &pending);

    assert_eq!(s.request, [0, 1]);
    assert_eq!(s.draw, Vec::<usize>::new());

    let half = |i: usize| match i {
        0 => Readiness::Ready,
        1 => Readiness::Pending,
        _ => Readiness::Empty,
    };
    let s = select(&tree, 0, &view(16.0), 16.0, &half);

    assert_eq!((s.draw.len(), s.request.as_slice()), (0, &[1][..]));

    let s = select(&tree, 0, &view(16.0), 16.0, &|i| {
        if i == 2 { Readiness::Empty } else { Readiness::Ready }
    });

    assert_eq!(s.draw, [0, 1]);
    assert_eq!(s.visible, [0, 1, 2], "no duplicates");
}

#[test]
fn the_far_side_of_the_globe_is_culled() {
    // On the globe: a tile at Lille and one at its antipode, both under an ADD root covering the Earth
    let near = sphere_tile(3.06, 50.63, 1000.0, 1e5, r#","content":{"uri":"near.glb"}"#);
    let far = sphere_tile(-176.94, -50.63, 1000.0, 1e5, r#","content":{"uri":"far.glb"}"#);
    let root = format!(
        r#"{{"boundingVolume":{{"sphere":[0,0,0,7000000]}},"geometricError":1e7,"refine":"ADD","children":[{near},{far}]}}"#
    );
    let tree = tileset(&root);
    let mut c = Camera::new(3.06, 50.63, 2.0);

    c.width = 1200.0;
    c.height = 800.0;
    c.globe = true;

    let s = select(&tree, 0, &c.view(), 16.0, &|i| {
        if i == 0 { Readiness::Empty } else { Readiness::Pending }
    });

    assert!(s.request.contains(&1) && !s.request.contains(&2), "{s:?}");
    assert!(!s.visible.contains(&2));
}
