//! The frame walked from its graph (`graph::FRAME`), without a GPU: each node a scene draws, in the graph's order, as a
//! backend draws it (`Drawn`: its view, its target, its parts). The sun's map and the camera's depth are targets of the
//! GPU's memory (`Targets`, `Gpu::target`); the frame's nodes (the frame, the shadows, the lights) one render pass, the
//! backend's; the features' ids the effects read a target too, drawn in the picking pass. A layer drawing off the frame
//! (`Pass::Offscreen`: a point cloud's lit points) draws into its own targets (`Resources::offscreen`), from the
//! camera, before the frame.
//!
//! The images in the scene (`SceneImages`: a photo laid on a quad, a panorama, a photo or a video thrown from a camera)
//! are nodes of the walk too: each projector's depth of the solid scene drawn from its view before the frame, and their
//! lists laid over the frame once the layers are drawn (the graph's overlays).
//!
//! Technique level: `View` is the caller's camera view, never read here; the lists are the layers' (`Listed`). The walk
//! draws neither the layers a page draws by itself on the device (`Id::PageLayers`) nor the effects and the picking
//! (`Id::Effects`, `Id::Pick`): their hosts do, before and after the frame. It does not know the camera, the layers nor
//! a GPU API. What a layer receives to prepare its draws is `LayerFrame`.
//!
//! The frame's work in the decided order (`docs/contribute/decisions.md`, "The frame") is `frame`'s: the results of the
//! tasks that finished, the changes, the tiles' selection, their uploads within the frame's budget (`upload`), the
//! labels, the draw, then the purge; a host (the page, the native app)
//! only asks for a frame and draws another while a flag is raised, or at the time `frame` gives.

pub mod nodes;

use super::draw::Pass;
use super::encode::takes_ordinal;
use super::graph::{Drawn, FRAME, Id, Listed, Part, Target};
use super::pages::SourcePages;
use super::picking::LAYERS_PICKED;
use super::view::{Clip, NO_CLIP};
use crate::shaders::SHADOW_MAP;
use glam::DVec2;
use isard_rhi::memory::{Gpu, Image, Object, TargetFormat};

/// The main thread's time a frame gives a placement of the labels worked out over several frames while the camera
/// moves (ms; `docs/contribute/decisions.md`, "Budgets"): a city's thousands of candidates take 3 to 14 ms at once
/// (`vector-3d`), a frame's worth on a phone
pub const PLACE_STEP_MS: f64 = 2.0;

/// Milliseconds for a label to fade in or out (`MapLibre`'s `fadeDuration`), and between two full placements while
/// the camera moves
pub const FADE_MS: f64 = 300.0;

/// What a layer receives to prepare its draws for a frame (Cesium's `FrameState`, deck.gl's `LayerContext`): the GPU's
/// memory to write into, the camera's view and the sun's, the camera as the layers over the ground read it, the
/// relief under them and the raster draped on them, the night, the images the backend makes for the frame. Made by
/// the backend each frame (and for each layer: its drape); no GPU object in it but the memory's port.
///
/// `View` is the caller's camera view and `Altitudes` the relief's altitudes kept on the CPU: the graphic engine reads
/// neither (it knows no camera and no relief), the layers that made the frame's types do.
pub struct LayerFrame<'a, View, Altitudes: ?Sized> {
    /// The GPU's memory: what the layers make and write
    pub gpu: &'a dyn Gpu,
    /// The frame's view
    pub view: &'a View,
    /// The sun's view over the ground (its shadows), when the sun shines
    pub sun: Option<&'a View>,
    /// The camera, as the layers read it
    pub camera: LayerCamera,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The relief: its pages, its exaggeration, its altitudes; None on flat ground
    pub relief: Option<Relief<'a, Altitudes>>,
    /// The raster layer draped on the layer prepared, when it is on the map
    pub drape: Option<SourcePages<'a>>,
    /// How dark the night is (0 to 1)
    pub night: f32,
    /// The canvas (device pixels)
    pub canvas: (u32, u32),
    /// Whether an effect reads the features' ids this frame (the picking's pass over the whole canvas)
    pub effect_ids: bool,
    /// The frame's time (ms, the host's clock): what fades in and out over time (the labels)
    pub now: f64,
    /// Whether the GPU draws into half floats (`TargetFormat::Heat`: a network's halo as a heat map)
    pub float_targets: bool,
    /// The images the backend makes for the frame, as the layers' groups bind them
    pub images: FrameImages,
}

impl<View, Altitudes: ?Sized> Clone for LayerFrame<'_, View, Altitudes> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<View, Altitudes: ?Sized> Copy for LayerFrame<'_, View, Altitudes> {}

impl<'a, View, Altitudes: ?Sized> LayerFrame<'a, View, Altitudes> {
    /// A frame that is only its `view` at `now` (ms, the host's clock), on flat ground, with nothing of a backend's:
    /// what the map's raster layers update in (they read its view, its time and the GPU's memory), and a test
    #[must_use]
    pub fn of_view(gpu: &'a dyn Gpu, view: &'a View, now: f64) -> Self {
        Self {
            gpu,
            view,
            sun: None,
            camera: LayerCamera::default(),
            pixel_ratio: 1.0,
            relief: None,
            drape: None,
            night: 0.0,
            canvas: (0, 0),
            effect_ids: false,
            now,
            float_targets: false,
            images: FrameImages::default(),
        }
    }
}

/// The camera as the layers read it (their anchor over the ground: `overlay::AnchorUniforms`), made by the caller from
/// its own view
#[derive(Clone, Copy, Debug, Default)]
pub struct LayerCamera {
    /// The view's center (Mercator)
    pub center: DVec2,
    /// Its zoom
    pub zoom: f64,
    /// Its bearing (degrees clockwise from north)
    pub bearing: f64,
    /// Its size, CSS pixels
    pub size: (f64, f64),
    /// What a clip depth (0 to 1) moves by for a thing to come nearer by its whole distance: a layer pulls what it
    /// draws towards the camera by a fraction of it (`overlay::AnchorUniforms`)
    pub bias: f64,
    /// The globe's horizon as the shaders test it: the eye from the sphere's center and the bound (w < 0: nothing
    /// hidden)
    pub horizon: [f32; 4],
}

/// The relief under the layers: its tiles' pages on the GPU, its vertical exaggeration, its altitudes kept on the CPU
/// (read by the layers that bound their fills or stand their models on it)
pub struct Relief<'a, Altitudes: ?Sized> {
    /// Its tiles on the GPU
    pub pages: SourcePages<'a>,
    /// Its vertical exaggeration
    pub exaggeration: f32,
    /// Its altitudes on the CPU
    pub altitudes: &'a Altitudes,
    /// Whether its altitudes, above the sea, are raised by the geoid's height to heights above the ellipsoid
    pub raised_by_geoid: bool,
}

impl<Altitudes: ?Sized> Clone for Relief<'_, Altitudes> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Altitudes: ?Sized> Copy for Relief<'_, Altitudes> {}

/// The images a backend makes for a frame (`gpu::Image`), by what the layers' groups bind: none where it makes none
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameImages {
    /// The icon atlas the patterns and symbols read, and its size (pixels)
    pub icons: Option<(Object, (u32, u32))>,
    /// The glyph atlas the symbols read (an array of pages), and the size of a page (pixels)
    pub glyphs: Option<(Object, (u32, u32))>,
    /// The solid scene's depth from the camera in a color (a layer asking for it: the labels hidden behind the
    /// buildings)
    pub scene_depth: Option<Object>,
}

/// The work of a frame on one host, which `frame` runs in its order: each method is a step, or a part of one
pub trait FrameSource {
    /// What a frame is drawn into (the canvas, a window's layer, an eye's texture)
    type Into<'a>;

    /// Takes the results of the tasks that finished: the tiles, the GPU's timings and reads, the probes' answers
    fn take_results(&mut self);

    /// Applies the changes the map signalled: the frame counted, the camera following the relief
    fn apply_changes(&mut self);

    /// Selects the tiles the camera's view wants, makes their requests and cancels those no longer wanted
    /// (`streaming`); the time (ms, the host's clock) a frame is needed though nothing changes (a request waiting for
    /// its turn, a retry, a cancel), None if none
    fn stream(&mut self) -> Option<f64>;

    /// The host's clock (ms)
    fn now(&self) -> f64;

    /// Opens the frame's time for its uploads to the GPU, one budget shared by every layer
    /// (`streaming::budgets::UPLOAD_MS`, or the host's loading profile's): when it ends (ms, `now`'s clock)
    fn start_uploads(&mut self) -> f64;

    /// Uploads the first tile come from its task, of the layers uploading theirs one after the other (the vector
    /// tiles, the point clouds), drawn by this frame; whether others still wait
    fn upload_next(&mut self) -> bool;

    /// Uploads the tiles of the layers holding a queue of their own (the relief, the raster layers, the 3D Tiles)
    /// until the time `start_uploads` gave, each one tile at least
    fn upload_layers(&mut self);

    /// Places the labels, under a time budget while the camera moves (`PLACE_STEP_MS`)
    ///
    /// # Errors
    ///
    /// The glyphs or the icons the host's GPU refused
    fn place_labels(&mut self) -> Result<(), String>;

    /// Draws the frame into `into`; whether a flag is still raised (tiles loading: another frame asked)
    ///
    /// # Errors
    ///
    /// What the host's GPU refused
    fn draw(&mut self, into: Self::Into<'_>) -> Result<bool, String>;

    /// After the draw, lets go what was freed: the GPU's objects, the pipelines no layer holds
    fn purge(&mut self);
}

/// When the host draws the next frame, as `frame` says
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Next {
    /// A flag is still raised (tiles loading): a frame now
    pub again: bool,
    /// A frame at this time (ms, the host's clock) though nothing changes; None if none
    pub wake_at: Option<f64>,
}

/// Runs a frame of `source` into `into`: its results, its changes, its tiles' selection, its uploads, its labels, its
/// draw, its purge (`docs/contribute/decisions.md`, "The frame"); when the next frame is wanted
///
/// # Errors
///
/// What the GPU refused of the labels or of the draw, the purge done all the same
pub fn frame<S: FrameSource>(source: &mut S, into: S::Into<'_>) -> Result<Next, String> {
    source.take_results();
    source.apply_changes();

    let wake_at = source.stream();

    upload(source);

    let drawn = source.place_labels().and_then(|()| source.draw(into));

    source.purge();
    drawn.map(|again| Next { again, wake_at })
}

/// The frame's upload step: the tiles come from their tasks uploaded until the frame's budget ends, one at least so
/// that the tiles never stop coming, the others on the next frames (`docs/contribute/decisions.md`, "Budgets"); then,
/// within the same time, those of the layers holding a queue of their own
pub fn upload<S: FrameSource + ?Sized>(source: &mut S) {
    let until = source.start_uploads();

    while source.upload_next() && source.now() < until {}
    source.upload_layers();
}

/// The lists of a frame: each list, what its handles name and how it is laid in the frame (`Layering`)
pub type Lists<'a> = Vec<Listed<'a>>;

/// What a frame draws: from the camera's `view`, its backdrop, the ground's and the layers' lists in the frame's order,
/// the sun's shadows and the night (with the sun's view)
pub struct Scene<'a, View> {
    /// The camera's
    pub view: &'a View,
    /// Behind and under the tiles (the backdrop's list)
    pub backdrop: Option<Listed<'a>>,
    /// The ground's and the layers' lists, in the frame's order, each laid as the engine says (`Layering`: on the
    /// copies of the world, above the shadows, in its columns)
    pub layers: Lists<'a>,
    /// The copies of the world besides the camera's view it reaches (`View::copies`), the repeating lists drawn again
    /// on each; empty, the view alone
    pub copies: &'a [View],
    /// The sun's shadows and the night: their list, and the sun's view
    pub shadows: Option<Shadows<'a, View>>,
    /// The camera's depth copied, while a frame copies it (what is under a screen point): its list, drawn into its own
    /// target (`Resources::offscreen`); None: not
    pub depth_copy: Option<Listed<'a>>,
    /// The clipping volume in the camera's local frame (`ClipVolume::in_view`; the sun's view shares it), `NO_CLIP`
    /// without one: every node's
    pub clip: Clip,
    /// The images in the scene: the projectors' depths before the frame, the images laid over it
    pub images: SceneImages<'a, View>,
    /// What the analyses of the scene draw: the observers' depths before the frame, the outlines over it
    pub analyses: SceneAnalyses<'a, View>,
}

impl<'a, View> Scene<'a, View> {
    /// A scene seen from `view` with nothing in it yet: no list, no copy of the world, nothing cut
    #[must_use]
    pub fn of(view: &'a View) -> Self {
        Self {
            view,
            backdrop: None,
            layers: Vec::new(),
            copies: &[],
            shadows: None,
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages::default(),
            analyses: SceneAnalyses::default(),
        }
    }
}

/// What the analyses of the scene draw in a frame (a viewshed, the lines of sight). Before the frame
/// (`Id::ViewshedDepths`), for each observer in turn: the solid scene's depth drawn from each face of its cube, as a
/// projector's is, then its comparison off the frame (`viewshed::Viewshed`). Over the frame once its layers are drawn
/// (`Id::Overlays`): the outlines in space after the images laid on quads, the viewshed's tint last
pub struct SceneAnalyses<'a, View> {
    /// Each face's view and the target its depth of the solid scene is drawn into (a layer of the cube:
    /// `Target::layer`), the observers in turn, six faces each
    pub observer_depths: Vec<(&'a View, Target<'a>)>,
    /// Each observer's comparison of its cube with the camera's depth, a list each, drawn into its own target
    /// (`Resources::offscreen`) after the observer's six faces: one cube serves the observers in turn
    pub comparisons: Lists<'a>,
    /// The outlines' lists (`outlines::Outlines`)
    pub outlines: Lists<'a>,
    /// The viewshed's tint and coverage volume, over everything
    pub tints: Lists<'a>,
}

impl<View> Default for SceneAnalyses<'_, View> {
    fn default() -> Self {
        Self {
            observer_depths: Vec::new(),
            comparisons: Vec::new(),
            outlines: Vec::new(),
            tints: Vec::new(),
        }
    }
}

/// The images in the scene as a frame draws them (`renderer::projections`): the solid scene's depth drawn from each
/// projector's view before the frame (`Id::ProjectorDepths`), then, over the frame once its layers are drawn
/// (`Id::Overlays`), the images laid on quads (behind what stands before them), then over the scene the panoramas' and
/// the projectors'
pub struct SceneImages<'a, View> {
    /// Each projector's view and the target its depth of the solid scene is drawn into
    /// (`ProjectorImage::depth_target`)
    pub depths: Vec<(&'a View, Target<'a>)>,
    /// The relief round the projectors and the analyses' observers within their ranges, loaded for them wherever the
    /// camera looks (`Ground::relief_list(true)`): drawn into their depths in place of the relief the camera sees (the
    /// lists of the same resources); None: the camera's relief, or flat ground
    pub observed_relief: Option<Listed<'a>>,
    /// The images laid on quads
    pub quads: Lists<'a>,
    /// The panoramas' images
    pub panoramas: Lists<'a>,
    /// The projectors' images
    pub projected: Lists<'a>,
}

impl<View> Default for SceneImages<'_, View> {
    fn default() -> Self {
        Self {
            depths: Vec::new(),
            observed_relief: None,
            quads: Vec::new(),
            panoramas: Vec::new(),
            projected: Vec::new(),
        }
    }
}

/// The sun's shadows and the night as a frame draws them: their list over the frame, how dark the night is (0: day,
/// the lights not drawn), the sun's view their map is drawn from
#[derive(Clone, Copy)]
pub struct Shadows<'a, View> {
    /// Their list, drawn over the frame's colors
    pub list: Listed<'a>,
    /// How dark the night is, 0 to 1: past 0 the layers' lights are drawn over it
    pub night: f32,
    /// The sun's view (from straight above at night without a sun)
    pub sun: &'a View,
}

/// The frame's targets: the sun's map, the camera's depth (each a depth packed in a color and the depth) and the
/// features' ids the effects read (in the picking pass's colors, and its depth), made while the frame needs them
#[derive(Default)]
pub struct Targets {
    sun: Option<(Image, Image)>,
    camera: Option<((Image, Image), (u32, u32))>,
    /// Whether something of the frame reads the camera's depth, besides its copy (`read_camera_depth`)
    camera_read: bool,
    ids: Option<((Image, Image), (u32, u32))>,
}

impl Targets {
    /// Made in `gpu`'s memory as the frame needs them: the sun's map with the `sun`, the camera's depth at the canvas's
    /// `size` with the `camera`'s readers (the shadows, an effect), the features' `ids` with an effect reading them;
    /// kept from frame to frame, let go when not needed. The camera's depth is drawn by the frame, unless
    /// `read_camera_depth` says nothing reads it
    ///
    /// # Errors
    ///
    /// When `size` passes the device's largest texture
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        size: (u32, u32),
        (sun, camera, ids): (bool, bool, bool),
    ) -> Result<(), String> {
        let pair = |side: (u32, u32)| -> Result<(Image, Image), String> {
            Ok((
                gpu.target(TargetFormat::Packed, side)?,
                gpu.target(TargetFormat::Depth, side)?,
            ))
        };

        self.sun = match (sun, self.sun.take()) {
            (false, _) => None,
            (true, Some(map)) => Some(map),
            (true, None) => Some(pair((SHADOW_MAP, SHADOW_MAP))?),
        };
        let sized = |wanted: bool, kept: Option<((Image, Image), (u32, u32))>| match (wanted, kept) {
            (false, _) => Ok(None),
            (true, Some(target)) if target.1 == size => Ok(Some(target)),
            (true, _) => pair(size).map(|target| Some((target, size))),
        };

        self.camera = sized(camera, self.camera.take())?;
        self.camera_read = camera;
        self.ids = sized(ids, self.ids.take())?;

        Ok(())
    }

    /// Says whether something of the frame reads the camera's depth, after `prepare`. When nothing does, its target is
    /// kept and the solid scene drawn into it by the frames that copy it alone (`Scene::depth_copy`): the buildings and
    /// the relief are not drawn twice in the frames of a move, which copy nothing
    pub const fn read_camera_depth(&mut self, read: bool) {
        self.camera_read = read;
    }

    /// The camera's depth as the layers read it: None in a frame that may not draw it (`read_camera_depth`)
    #[must_use]
    pub fn depth_for_layers(&self) -> Option<Object> {
        self.camera_depth().filter(|_| self.camera_read)
    }

    /// The camera's depth in a color, as the shadows and the effects read it
    #[must_use]
    pub fn camera_depth(&self) -> Option<Object> {
        self.camera.as_ref().map(|((color, _), _)| color.object())
    }

    /// The features' ids in the picking pass's colors, as the effects read them
    #[must_use]
    pub fn ids(&self) -> Option<Object> {
        self.ids.as_ref().map(|((color, _), _)| color.object())
    }

    /// The sun's map's depth, as the shadows read it
    #[must_use]
    pub fn sun_map(&self) -> Option<Object> {
        self.sun.as_ref().map(|(_, depth)| depth.object())
    }

    /// The camera's depth: its color (the depth packed) and its depth, as a backend reads them (the labels hidden
    /// behind the buildings, a point's depth read back)
    #[must_use]
    pub fn camera(&self) -> Option<(&Image, &Image)> {
        self.camera.as_ref().map(|((color, depth), _)| (color, depth))
    }

    /// The sun's map: its color (the depth packed) and its depth
    #[must_use]
    pub fn sun(&self) -> Option<(&Image, &Image)> {
        self.sun.as_ref().map(|(color, depth)| (color, depth))
    }
}

/// Whether the frame's graph draws `listed` in the layers' `pass`: a list with draws there, or a part the host draws
/// itself in its place (`draw::Placeholder`) by the passes it declares, its list empty
#[must_use]
pub fn takes_part_in(listed: &Listed<'_>, pass: Pass) -> bool {
    listed.list.draws_in(pass) || (listed.list.passes.has(pass) && listed.resources.backend().is_some())
}

/// The lists of `layers` numbered in the features' ids an effect reads, in the order of their ordinals (from 1); None
/// past those a picking pass tells apart (`LAYERS_PICKED`): the frame is then drawn without the ids
#[must_use]
pub fn numbered_in_ids<'s, 'a>(layers: &'s [Listed<'a>]) -> Option<Vec<&'s Listed<'a>>> {
    let numbered: Vec<_> = layers
        .iter()
        .filter(|listed| takes_part_in(listed, Pass::Pick) && takes_ordinal(listed))
        .collect();

    (numbered.len() <= LAYERS_PICKED).then_some(numbered)
}

/// The nodes of `scene`'s frame, in the graph's order, drawn into `targets` (`Targets::prepare`)
#[must_use]
pub fn walk<'a, View>(scene: &Scene<'a, View>, targets: &'a Targets) -> Vec<Drawn<'a, View>> {
    let drawn_in = |pass: Pass| -> Lists<'a> {
        scene
            .layers
            .iter()
            .copied()
            .filter(|listed| takes_part_in(listed, pass))
            .collect()
    };
    let solid = drawn_in(Pass::Depth);
    let pair = |(color, depth): &'a (Image, Image)| Some(depth_target((color, depth)));
    let mut nodes: Vec<Drawn<'a, View>> = Vec::new();

    for node in FRAME {
        let part = |pass, lists| Part {
            node: node.name,
            pass,
            lists,
            copies: &[],
        };

        match node.id {
            Id::SunDepth => {
                if let (Some(shadows), Some(map)) = (&scene.shadows, &targets.sun) {
                    nodes.push(Drawn {
                        view: shadows.sun,
                        off_camera: true,
                        clip: scene.clip,
                        // Only its depth is read (compared): its packed color let go after the pass
                        target: Some(Target {
                            keep_colors: false,
                            ..depth_target((&map.0, &map.1))
                        }),
                        parts: vec![part(Pass::Depth, solid.clone())],
                    });
                }
            }
            Id::SceneDepth => {
                let copied = scene
                    .depth_copy
                    .is_some_and(|copy| copy.list.draws_in(Pass::Offscreen));

                if let Some((depth, _)) = &targets.camera
                    && (targets.camera_read || copied)
                {
                    nodes.push(Drawn {
                        view: scene.view,
                        off_camera: false,
                        clip: scene.clip,
                        target: pair(depth),
                        parts: vec![part(Pass::Depth, solid.clone())],
                    });
                }
            }
            // The solid scene from each face of the observers' cubes and each observer's comparison, then the solid
            // scene from each projector, into their depths
            Id::ViewshedDepths => nodes.extend(observers(scene, &solid, node.name)),
            Id::ProjectorDepths => nodes.extend(depths_from_points(scene, &solid, node.name, &scene.images.depths)),
            // What is laid over the scene into the frame's pass, after the layers: the images on quads, the outlines,
            // the panoramas' images, the projectors', the viewshed's tint, five parts in this order while there is one
            Id::Overlays => {
                if let Some(frame) = nodes.iter_mut().find(|n| n.target.is_none()) {
                    frame.parts.extend(overlays(scene, node.name));
                }
            }
            // Each layer drawing off the frame, into its own targets (a point cloud's lit points), from the camera
            Id::Offscreen => nodes.extend(off_frame(scene, node.name)),
            // The camera's depth copied small, read back for what is under a screen point
            Id::DepthCopy => nodes.extend(depth_copy(scene, node.name)),
            Id::Frame => nodes.push(frame_node(scene, node.name)),
            // The labels over the shadows and the night, into the frame's pass, before the overlays alone
            Id::AboveShadows => {
                if let (Some(part), Some(frame)) = (
                    above_shadows(scene, node.name),
                    nodes.iter_mut().find(|n| n.target.is_none()),
                ) {
                    frame.parts.push(part);
                }
            }
            // Into the frame's pass, after it
            Id::Shadows | Id::Lights => {
                let Some(shadows) = &scene.shadows else {
                    continue;
                };
                let Some(frame) = nodes.iter_mut().find(|n| n.target.is_none()) else {
                    continue;
                };

                if node.id == Id::Shadows {
                    frame.parts.push(part(Pass::Color, vec![shadows.list]));
                } else if shadows.night > 0.0 {
                    frame.parts.push(part(Pass::Lights, drawn_in(Pass::Lights)));
                }
            }
            // The features' ids the effects read: the picking pass over the canvas, each layer's ordinal in turn (the
            // backend's: the lists drawing colors in it), the relief's depth first; none past the ordinals there are
            Id::Ids => {
                if let Some((ids, _)) = &targets.ids
                    && numbered_in_ids(&scene.layers).is_some()
                {
                    nodes.push(Drawn {
                        view: scene.view,
                        off_camera: false,
                        clip: scene.clip,
                        target: Some(ids_target((&ids.0, &ids.1))),
                        // On the copies of the world too, as the frame the effects are laid over
                        parts: vec![Part {
                            copies: scene.copies,
                            ..part(Pass::Pick, drawn_in(Pass::Pick))
                        }],
                    });
                }
            }
            // Drawn outside the walk: the page's own layers, the effects, the picking
            _ => {}
        }
    }

    nodes
}

/// A node per depth of the solid scene drawn from a point (`depths`: a projector's, `SceneImages::depths`; a face of an
/// observer's cube, `SceneAnalyses::observer_depths`): the `solid` lists drawn from its view into its target, the scene
/// as it stands, the relief round those points first in place of the camera's (`SceneImages::observed_relief`); `name`
/// the graph's node's
fn depths_from_points<'a, View>(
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
fn observers<'a, View>(scene: &Scene<'a, View>, solid: &Lists<'a>, name: &'static str) -> Vec<Drawn<'a, View>> {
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
fn overlays<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Vec<Part<'a, View>> {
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

/// A depth packed in `color` with its `depth`, both cleared, the depth kept: the sun's map's, the camera's, a probe's
fn depth_target<'a>((color, depth): (&'a Image, &'a Image)) -> Target<'a> {
    Target {
        colors: vec![color],
        depth: Some(depth),
        layer: 0,
        load_colors: false,
        viewport: None,
        clear_when_empty: false,
        keep_colors: true,
        depth_ops: isard_rhi::encode::DepthOps {
            load: false,
            keep: true,
        },
        mips: &[],
    }
}

/// The features' ids an effect reads, in a color: the depth they are tested against let go after the pass, not written
/// to memory
fn ids_target<'a>(images: (&'a Image, &'a Image)) -> Target<'a> {
    Target {
        depth_ops: isard_rhi::encode::DepthOps {
            load: false,
            keep: false,
        },
        ..depth_target(images)
    }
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
fn depth_copy<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Option<Drawn<'a, View>> {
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

/// The frame's node: its backdrop, then the ground's and the layers' lists in their order, drawn again on the copies
/// of the world; with a sun, the labels apart (`above_shadows`); `name` the graph's node's
fn frame_node<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Drawn<'a, View> {
    let backdrop = scene.backdrop.into_iter();
    // With a sun, the labels wait for the end: the shadows and the night darken all the rest, under them
    let lists = scene
        .layers
        .iter()
        .copied()
        .filter(|l| scene.shadows.is_none() || !l.layering.above_shadows);

    Drawn {
        view: scene.view,
        off_camera: false,
        clip: scene.clip,
        target: None,
        parts: vec![Part {
            node: name,
            pass: Pass::Color,
            lists: backdrop.chain(lists).collect(),
            copies: scene.copies,
        }],
    }
}

/// With a sun, the part of the frame's pass drawing the labels over the shadows and the night
/// (`Layering::above_shadows`), in their order; none without a sun or a label; `name` the graph's node's
fn above_shadows<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Option<Part<'a, View>> {
    let above: Lists<'a> = scene
        .layers
        .iter()
        .copied()
        .filter(|l| l.layering.above_shadows)
        .collect();

    (scene.shadows.is_some() && !above.is_empty()).then_some(Part {
        node: name,
        pass: Pass::Color,
        lists: above,
        copies: scene.copies,
    })
}

/// The nodes of the layers drawing off the frame (`Pass::Offscreen`), each into its own targets
/// (`Resources::offscreen`: a point cloud's lit points), from the camera; `name` the graph's node's
fn off_frame<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Vec<Drawn<'a, View>> {
    scene
        .layers
        .iter()
        .filter_map(|&listed| {
            let target = listed.resources.offscreen(listed.list).filter(|target| {
                listed.list.draws_in(Pass::Offscreen)
                    || (target.clear_when_empty && listed.list.passes.has(Pass::Offscreen))
            })?;

            Some(Drawn {
                view: scene.view,
                off_camera: false,
                clip: scene.clip,
                target: Some(target),
                parts: vec![Part {
                    node: name,
                    pass: Pass::Offscreen,
                    lists: vec![listed],
                    copies: &[],
                }],
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::draw::Passes;

    /// A host recording the order of its steps, a request due at 250 ms
    #[derive(Default)]
    struct Host(Vec<&'static str>);

    impl FrameSource for Host {
        type Into<'a> = bool;

        fn take_results(&mut self) {
            self.0.push("results");
        }

        fn apply_changes(&mut self) {
            self.0.push("changes");
        }

        fn stream(&mut self) -> Option<f64> {
            self.0.push("stream");
            Some(250.0)
        }

        fn now(&self) -> f64 {
            0.0
        }

        fn start_uploads(&mut self) -> f64 {
            self.0.push("uploads");
            crate::streaming::budgets::UPLOAD_MS
        }

        fn upload_next(&mut self) -> bool {
            self.0.push("upload");
            // Two tiles waiting: both uploaded within the budget
            self.0.iter().filter(|&&step| step == "upload").count() < 2
        }

        fn upload_layers(&mut self) {
            self.0.push("layers' uploads");
        }

        fn place_labels(&mut self) -> Result<(), String> {
            self.0.push("labels");
            Ok(())
        }

        fn draw(&mut self, loading: bool) -> Result<bool, String> {
            self.0.push("draw");
            Ok(loading)
        }

        fn purge(&mut self) {
            self.0.push("purge");
        }
    }

    #[test]
    fn a_frame_runs_its_steps_in_the_decided_order_and_gives_its_wake() {
        let mut host = Host::default();
        let next = frame(&mut host, true);

        assert_eq!(
            host.0,
            [
                "results",
                "changes",
                "stream",
                "uploads",
                "upload",
                "upload",
                "layers' uploads",
                "labels",
                "draw",
                "purge"
            ]
        );
        assert_eq!(
            next,
            Ok(Next {
                again: true,
                wake_at: Some(250.0)
            })
        );
    }

    /// A host whose clock is already past the uploads' budget, `waiting` tiles come
    struct Late {
        waiting: u32,
    }

    impl FrameSource for Late {
        type Into<'a> = ();

        fn take_results(&mut self) {}

        fn apply_changes(&mut self) {}

        fn stream(&mut self) -> Option<f64> {
            None
        }

        fn now(&self) -> f64 {
            100.0
        }

        fn start_uploads(&mut self) -> f64 {
            0.0
        }

        fn upload_next(&mut self) -> bool {
            self.waiting = self.waiting.saturating_sub(1);
            self.waiting > 0
        }

        fn upload_layers(&mut self) {}

        fn place_labels(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn draw(&mut self, (): ()) -> Result<bool, String> {
            Ok(self.waiting > 0)
        }

        fn purge(&mut self) {}
    }

    #[test]
    fn a_frame_past_its_upload_budget_still_uploads_one_tile() {
        let mut host = Late { waiting: 3 };

        assert_eq!(frame(&mut host, ()).map(|next| next.again), Ok(true));
        assert_eq!(host.waiting, 2);
    }

    /// A camera's view, never read by the walk
    #[derive(Clone, Copy)]
    struct View;
    use crate::renderer::draw::Resources;
    use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Span};
    use isard_rhi::memory::Handle;
    use isard_rhi::memory::Numbers;

    /// A layer of one draw of `material`, in `passes`, its targets off the frame `target` if any
    struct Layer<'a> {
        list: DrawList,
        target: Option<&'a (Image, Image, Image)>,
    }

    impl<'a> Layer<'a> {
        fn new(material: Material, target: Option<&'a (Image, Image, Image)>) -> Self {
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

        fn offscreen(&self, _: &crate::renderer::draw::DrawList) -> Option<Target<'_>> {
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

    /// A list of no draw, into a page
    struct Blank {
        list: DrawList,
        page: Image,
        clear_when_empty: bool,
    }

    impl Resources for Blank {
        fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
            None
        }

        fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
            None
        }

        fn offscreen(&self, _: &DrawList) -> Option<Target<'_>> {
            Some(Target {
                clear_when_empty: self.clear_when_empty,
                ..Target::new(vec![&self.page], None)
            })
        }
    }

    #[test]
    fn a_page_with_nothing_drawn_into_it_is_cleared_when_its_target_says_so() {
        let gpu = Numbers::default();
        let passes = |clear_when_empty, passes| {
            let mut list = DrawList::default();

            list.clear(passes);

            let blank = Blank {
                list,
                page: gpu.target(TargetFormat::Packed, (8, 8)).expect("a target"),
                clear_when_empty,
            };
            let view = View;
            let scene = Scene {
                view: &view,
                backdrop: None,
                copies: &[],
                layers: vec![(&blank.list, &blank as &dyn Resources).into()],
                shadows: None,
                analyses: SceneAnalyses::default(),
                depth_copy: None,
                clip: NO_CLIP,
                images: SceneImages::default(),
            };

            off_frame(&scene, "pages").len()
        };
        let offscreen = Passes::NONE.with(Pass::Offscreen);

        assert_eq!(passes(true, offscreen), 1, "what its slot held before is cleared");
        assert_eq!(passes(false, offscreen), 0);
        assert_eq!(passes(true, Passes::NONE), 0, "a list not drawn off the frame");
    }

    #[test]
    fn a_layer_drawing_off_the_frame_its_own_node_before_it() {
        let gpu = Numbers::default();
        let made = |format| gpu.target(format, (8, 8)).expect("a target");
        let targets = (
            made(TargetFormat::Packed),
            made(TargetFormat::Packed),
            made(TargetFormat::DepthAlone),
        );
        let lit = Layer::new(Material::Points { lit: true }, Some(&targets));
        // Lit points without targets (a canvas past the GPU's largest texture): no node of theirs
        let without = Layer::new(Material::Points { lit: true }, None);
        let plain = Layer::new(Material::Points { lit: false }, None);

        let view = View;
        let scene = Scene {
            view: &view,
            backdrop: None,
            copies: &[],
            layers: vec![
                (&lit.list, &lit as &dyn Resources).into(),
                (&without.list, &without as &dyn Resources).into(),
                (&plain.list, &plain as &dyn Resources).into(),
            ],
            shadows: None,
            analyses: SceneAnalyses::default(),
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages::default(),
        };
        let targets_of_frame = Targets::default();
        let nodes = walk(&scene, &targets_of_frame);
        let off: Vec<&Drawn<View>> = nodes
            .iter()
            .filter(|n| n.parts.iter().any(|p| p.pass == Pass::Offscreen))
            .collect();
        let frame = nodes.iter().position(|n| n.target.is_none()).expect("the frame");
        let first_off = nodes
            .iter()
            .position(|n| n.parts.iter().any(|p| p.pass == Pass::Offscreen))
            .expect("an offscreen node");

        assert_eq!(off.len(), 1);
        assert_eq!(off[0].target.as_ref().map(|t| t.colors.len()), Some(2));
        assert!(first_off < frame, "drawn off the frame before it");
    }

    #[test]
    fn a_backends_part_in_its_place_in_the_passes_it_declares() {
        use crate::renderer::draw::{Passes, Placeholder};

        let gpu = Numbers::default();
        let mut targets = Targets::default();

        targets
            .prepare(&gpu, (8, 8), (false, true, false))
            .expect("the camera's depth");

        // The relief's ground in the depth's passes, a layer in none: only the first drawn into the camera's depth
        let ground = Placeholder::new(7, Passes::NONE.with(Pass::Depth));
        let idle = Placeholder::new(8, Passes::NONE);

        let view = View;
        let scene = Scene {
            view: &view,
            backdrop: None,
            copies: &[],
            layers: vec![
                (&ground.list, &ground as &dyn Resources).into(),
                (&idle.list, &idle as &dyn Resources).into(),
            ],
            shadows: None,
            analyses: SceneAnalyses::default(),
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages::default(),
        };
        let nodes = walk(&scene, &targets);
        let depth = nodes
            .iter()
            .find(|n| n.parts.iter().any(|p| p.pass == Pass::Depth))
            .expect("the camera's depth");
        let parts: Vec<Option<u32>> = depth.parts[0].lists.iter().map(|l| l.resources.backend()).collect();

        assert_eq!(parts, [Some(7)]);
    }

    #[test]
    fn the_solid_scene_is_drawn_from_the_camera_only_when_its_depth_is_read_or_copied() {
        let gpu = Numbers::default();
        let building = Layer::new(
            Material::Blocks {
                translucent: false,
                source: crate::renderer::draw::Blocks::Batches,
            },
            None,
        );
        let copy = Layer::new(Material::DepthCopy, None);
        // The copy's list in a frame that copies nothing
        let mut no_copy = Layer::new(Material::DepthCopy, None);

        no_copy.list.clear(Passes::NONE.with(Pass::Offscreen));

        let depth_drawn = |read: bool, copy: &Layer<'_>| {
            let mut targets = Targets::default();

            targets
                .prepare(&gpu, (8, 8), (false, true, false))
                .expect("the camera's depth");
            targets.read_camera_depth(read);
            assert_eq!(targets.depth_for_layers().is_some(), read);

            let mut scene = Scene::of(&View);

            scene.layers = vec![listed(&building)];
            scene.depth_copy = Some(listed(copy));

            walk(&scene, &targets)
                .iter()
                .any(|node| node.parts.iter().any(|part| part.pass == Pass::Depth))
        };

        assert!(!depth_drawn(false, &no_copy), "a frame of a move, nothing reading it");
        assert!(depth_drawn(false, &copy), "the first frame after the move copies it");
        assert!(depth_drawn(true, &no_copy), "the shadows, a label behind a building");
    }

    #[test]
    fn the_frame_draws_its_lists_on_the_copies_and_the_labels_in_their_place_without_a_sun() {
        use super::super::graph::Layering;

        let plain = Layer::new(Material::Points { lit: false }, None);
        let label = Layer::new(Material::Points { lit: false }, None);

        let view = View;
        let copies = [View];
        let laid = |layer: &'static str| Layering {
            above_shadows: layer == "label",
            columns: (layer == "label").then_some([0.0, 4.0]),
            ..Layering::PLAIN
        };
        let scene = Scene {
            view: &view,
            backdrop: None,
            copies: &copies,
            layers: vec![
                Listed {
                    layering: laid("plain"),
                    ..(&plain.list, &plain as &dyn Resources).into()
                },
                Listed {
                    layering: laid("label"),
                    ..(&label.list, &label as &dyn Resources).into()
                },
            ],
            shadows: None,
            analyses: SceneAnalyses::default(),
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages::default(),
        };
        let targets = Targets::default();
        let nodes = walk(&scene, &targets);
        let frame = nodes.iter().find(|n| n.target.is_none()).expect("the frame");

        // Without a sun nothing darkens the rest: the labels in their order, no part above the shadows
        assert_eq!(frame.parts.len(), 1);
        assert_eq!(frame.parts[0].copies.len(), 1);
        assert_eq!(frame.parts[0].lists.len(), 2);
        assert_eq!(frame.parts[0].lists[1].layering.columns, Some([0.0, 4.0]));
    }

    #[test]
    fn the_features_ids_are_drawn_on_the_copies_of_the_world_as_the_frame_is() {
        let gpu = Numbers::default();
        let picked = Layer::new(Material::Points { lit: false }, None);
        let view = View;
        let copies = [View, View];
        let scene = Scene {
            view: &view,
            backdrop: None,
            copies: &copies,
            layers: vec![(&picked.list, &picked as &dyn Resources).into()],
            shadows: None,
            analyses: SceneAnalyses::default(),
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages::default(),
        };
        let mut targets = Targets::default();

        // An effect reads the features' ids
        targets
            .prepare(&gpu, (8, 8), (false, false, true))
            .expect("the targets");

        let nodes = walk(&scene, &targets);
        let ids = nodes
            .iter()
            .find(|node| node.parts.iter().any(|part| part.pass == Pass::Pick))
            .expect("the ids' pass");

        assert_eq!(ids.parts[0].lists.len(), 1);
        assert_eq!(ids.parts[0].copies.len(), 2);

        // The effects read its colors alone: its depth, a canvas of it, is not written to memory
        let target = ids.target.as_ref().expect("the ids' target");

        assert!(target.keep_colors);
        assert!(!target.depth_ops.keep);
    }

    #[test]
    fn past_the_ordinals_of_the_alpha_channel_the_frame_is_drawn_without_the_features_ids() {
        let gpu = Numbers::default();
        let picked = Layer::new(Material::Points { lit: false }, None);
        let mut scene = Scene::of(&View);
        let mut targets = Targets::default();

        targets
            .prepare(&gpu, (8, 8), (false, false, true))
            .expect("the targets");
        scene.layers = vec![(&picked.list, &picked as &dyn Resources).into(); 255];

        let passes = |scene: &Scene<'_, View>| {
            walk(scene, &targets)
                .iter()
                .flat_map(|node| &node.parts)
                .map(|part| (part.pass, part.lists.len()))
                .collect::<Vec<_>>()
        };

        assert!(passes(&scene).contains(&(Pass::Pick, 255)));

        // The 256th layer
        scene.layers.push((&picked.list, &picked as &dyn Resources).into());

        let drawn = passes(&scene);

        assert!(drawn.contains(&(Pass::Color, 256)));
        assert!(!drawn.iter().any(|(pass, _)| *pass == Pass::Pick));
    }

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
            view: &view,
            backdrop: None,
            copies: &[],
            layers: vec![(&solid.list, &solid as &dyn Resources).into()],
            shadows: None,
            depth_copy: None,
            clip: NO_CLIP,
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

    /// A layer's list and what its handles name, as a scene takes them
    fn listed<'a>(layer: &'a Layer<'a>) -> Listed<'a> {
        (&layer.list, layer as &dyn Resources).into()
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
            view: &view,
            backdrop: None,
            copies: &[],
            layers: vec![listed(&solid)],
            shadows: None,
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages::default(),
            analyses: SceneAnalyses {
                observer_depths: (0..12).map(|_| (&face, depth_target((&cube, &depth)))).collect(),
                comparisons: compared.iter().map(listed).collect(),
                tints: vec![listed(&tint)],
                ..SceneAnalyses::default()
            },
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
            view: &view,
            backdrop: None,
            copies: &[],
            layers: vec![(&solid.list, &solid as &dyn Resources).into()],
            shadows: None,
            analyses: SceneAnalyses::default(),
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages {
                depths: vec![(&from, depth_target((&packed, &depth)))],
                observed_relief: None,
                quads: vec![(&quad.list, &quad as &dyn Resources).into()],
                panoramas: Vec::new(),
                projected: vec![(&projected.list, &projected as &dyn Resources).into()],
            },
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
            view: &view,
            backdrop: None,
            copies: &[],
            layers: vec![
                (&relief.list, &relief as &dyn Resources).into(),
                (&solid.list, &solid as &dyn Resources).into(),
            ],
            shadows: None,
            analyses: SceneAnalyses::default(),
            depth_copy: None,
            clip: NO_CLIP,
            images: SceneImages {
                depths: vec![(&from, depth_target((&packed, &depth)))],
                observed_relief: Some((&observed, &relief as &dyn Resources).into()),
                ..SceneImages::default()
            },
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
