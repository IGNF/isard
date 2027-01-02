//! What a frame is given: to each layer before it, what it prepares its draws from (`LayerFrame`); to the walk
//! (`frame::walk`), what to draw (`Scene`, with its images, its analyses and its shadows) and the targets it draws into
//! (`Targets`).
//!
//! `View` is the caller's camera view, never read here.

use crate::renderer::graph::{Listed, Target};
use crate::renderer::pages::SourcePages;
use crate::renderer::view::{Clip, NO_CLIP};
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
    pub(super) sun: Option<(Image, Image)>,
    pub(super) camera: Option<((Image, Image), (u32, u32))>,
    /// Whether something of the frame reads the camera's depth, besides its copy (`read_camera_depth`)
    pub(super) camera_read: bool,
    pub(super) ids: Option<((Image, Image), (u32, u32))>,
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
