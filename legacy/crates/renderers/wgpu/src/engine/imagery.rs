//! The images in the scene the page sets through the engine, each a layer of the map (removed by `removeLayer`): a set of
//! panoramas, one shown at a time (`addPanoramas`, `setPanorama`), and the videos and photos in the scene
//! (`addSceneImage`): thrown from a camera (a projector, its camera given as JSON or taken from a drone video's metadata
//! at its time) or laid on a quad. Their state and their frame are `isard_engine::imagery`'s (the same on Metal); what
//! the frame draws of them comes from the frame's walk (`frame::SceneImages`). Here only the page's calls read, and the
//! views the projectors' depths are drawn from (wgpu's view groups).

use crate::engine::Engine;
use crate::engine::timing::{FrameParts, Part};
use crate::host::DecodedImage;
use crate::layer::{Encode, Frame, Layer};
use crate::render::shared::view::{NO_CLIP, ViewGroup, write_as};
use glam::DVec3;
use isard_engine::imagery::{ImageryFrame, NewPlace, PanoramaSet, SceneImage};
use isard_engine::map::Slot;
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_graphic_engine::renderer::frame::SceneImages;
use isard_graphic_engine::renderer::graph::Drawn;
use isard_graphic_engine::renderer::projections::projectors::SIDE;
use isard_layers::imagery::klv;
use isard_layers::imagery::read::CameraCalibration;
use isard_map::camera::View;
use isard_map::camera::observer::Observer;
use isard_rhi::encode::Commands as _;
use isard_rhi::memory::{Gpu as _, Image, Object, TargetFormat};
use isard_rhi::wgpu::encode::WgpuCommands;
use std::any::Any;
use wasm_bindgen::prelude::*;

/// Drawn by the frame's walk, over the frame: nothing through the layers' passes
impl Layer for SceneImage {
    fn prepare(&mut self, _frame: &Frame) -> bool {
        false
    }
}

/// Drawn by the frame's walk, over the frame: nothing through the layers' passes
impl Layer for PanoramaSet {
    fn prepare(&mut self, _frame: &Frame) -> bool {
        false
    }
}

/// The depth the projectors' depths of the scene are drawn with in turn, and the view each is drawn from (one per
/// projector, in their order)
#[derive(Default)]
pub(in crate::engine) struct Imagery {
    projector_depth: Option<Image>,
    views: Vec<ViewGroup>,
}

/// The page's quad corners (`QuadCorners`): from the image's top left, clockwise, each its longitude, latitude and
/// metres above the ground (0 where left out)
fn corners(corners: &[Vec<f64>]) -> [DVec3; 4] {
    let at = |k: usize, i: usize| corners.get(k).and_then(|c| c.get(i)).copied().unwrap_or(0.0);

    std::array::from_fn(|k| DVec3::new(at(k, 0), at(k, 1).clamp(-85.0, 85.0), at(k, 2)))
}

/// The page's place of an image in the scene, as JSON: `{"camera": ProjectorCamera | null}` (null: none yet, a drone
/// video's taken from its metadata) or `{"corners": QuadCorners}`
fn page_place(place: &str) -> Result<NewPlace, crate::host::Error> {
    let error = |e: serde_json::Error| crate::host::Error::from(format!("image in the scene: {e}").as_str());
    let mut place: serde_json::Value = serde_json::from_str(place).map_err(error)?;

    if let Some(page) = place.get_mut("corners") {
        let page: Vec<Vec<f64>> = serde_json::from_value(page.take()).map_err(error)?;

        return Ok(NewPlace::Corners(corners(&page)));
    }

    let camera = place.get_mut("camera").map(serde_json::Value::take).unwrap_or_default();

    Ok(NewPlace::Camera(serde_json::from_value(camera).map_err(error)?))
}

impl Engine {
    /// The layers of the map that are a `T`
    fn layers_of<T: 'static>(&self) -> impl Iterator<Item = &T> {
        self.map.layers.iter().filter_map(|(_, slot)| match slot {
            Slot::Layer(layer) => (layer.as_ref() as &dyn Any).downcast_ref::<T>(),
            Slot::Raster(_) => None,
        })
    }

    /// Whether the camera's depth of the solid scene is read: a panorama with an image, a projector with one
    pub(in crate::engine) fn imagery_wants_scene_depth(&self) -> bool {
        self.layers_of::<PanoramaSet>().any(PanoramaSet::shows)
            || self.layers_of::<SceneImage>().any(SceneImage::throws)
    }

    /// Where the projectors throwing an image stand, and how far
    pub(in crate::engine) fn projector_observers(&self) -> impl Iterator<Item = &Observer> {
        self.layers_of::<SceneImage>().filter_map(SceneImage::observer)
    }

    /// What the frame's walk draws of the images in the scene: the projectors' depths, the relief round them
    /// (`Map::observed_relief`'s), the images over the frame
    pub(in crate::engine) fn scene_images<'a>(
        &'a self,
        observed_relief: Option<&'a DrawList>,
    ) -> SceneImages<'a, View> {
        let images: Vec<&SceneImage> = self.layers_of().collect();
        let panoramas: Vec<&PanoramaSet> = self.layers_of().collect();
        let observed_relief = observed_relief.map(|list| (list, &self.map.ground as &dyn Resources).into());

        isard_engine::imagery::scene_images(
            &images,
            &panoramas,
            (self.imagery.projector_depth.as_ref(), observed_relief),
        )
    }

    /// Records the walk's node of the `index`-th projector's depth (`frame::walk`, `Id::ProjectorDepths`): its lists
    /// (the relief round the projectors, the layers' solid surfaces) drawn from its view into its target
    pub(in crate::engine) fn encode_projector_depth(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut FrameParts>,
        (drawn, index): (&Drawn<'_, View>, usize),
    ) {
        let (Some(target), Some(group)) = (&drawn.target, self.imagery.views.get(index)) else {
            return;
        };
        let mut commands = WgpuCommands::new(encoder, (&self.shared.memory, &self.shared.backend));
        let encode = Encode {
            view: drawn.view,
            view_group: &group.group,
            view_uniforms: &group.uniforms,
            // The scene as it stands (`NO_CLIP`)
            clipped: false,
            ..*encode
        };

        commands.time_next(parts.as_mut().and_then(|p| p.next(Part::Projectors)));
        // A target freed this frame: nothing drawn into it
        let _drawn = commands.pass(&target.pass(), |pass| {
            self.encode_depth_lists(pass.raw(), drawn, &encode);
        });
    }

    /// Where the projector of image `id` stands and looks after `change` (`SceneImage::camera`, on the relief the map
    /// has loaded); drawn again
    fn place_projector(&mut self, id: u32, change: impl FnOnce(&mut SceneImage)) {
        let Some(image) = self.layer_mut::<SceneImage>(id) else {
            return;
        };

        change(image);

        let ground = |[lon, lat]: [f64; 2]| self.map.elevation_at(lon, lat);
        let camera = self.layer::<SceneImage>(id).and_then(|image| image.camera(&ground));

        if let (Some(camera), Some(image)) = (camera, self.layer_mut::<SceneImage>(id)) {
            image.aim(&camera);
        }
        (self.redraw)();
    }

    /// The images' frame seen from `view` on a canvas of `size` (device pixels), with the camera's depth of the solid
    /// scene (`camera_depth`): `isard_engine::imagery`'s, each image on the ground under it; the projectors' views
    /// written for their depths
    pub(in crate::engine) fn prepare_imagery(&mut self, view: &View, size: (u32, u32), camera_depth: Option<Object>) {
        // The ground under each image, read before the images are changed
        let grounds: Vec<Option<f64>> = self
            .layers_of::<SceneImage>()
            .map(|image| {
                let at = image.position();

                self.relief_at(isard_geodesy::crs::mercator(at.x, at.y))
            })
            .collect();
        let frame = ImageryFrame {
            view,
            canvas: size,
            flat: self.map.terrain.is_none() && view.globe.factor <= 0.0,
            street: self.map.nav.camera.first_person.is_some(),
            camera_depth,
        };
        let memory = &self.shared.memory;
        let mut grounds = grounds.into_iter();

        for (_, slot) in self.map.layers.iter_mut() {
            let Slot::Layer(layer) = slot else {
                continue;
            };
            let layer = layer.as_mut() as &mut dyn Any;

            if let Some(set) = layer.downcast_mut::<PanoramaSet>() {
                set.prepare(memory, &frame);
            } else if let Some(image) = layer.downcast_mut::<SceneImage>() {
                image.prepare(memory, &frame, grounds.next().flatten());
            }
        }

        // The projectors' shared depth and their views, as many as throw an image
        let views: Vec<View> = self
            .layers_of::<SceneImage>()
            .filter_map(SceneImage::projector_view)
            .cloned()
            .collect();

        if !views.is_empty() && self.imagery.projector_depth.is_none() {
            self.imagery.projector_depth = memory.target(TargetFormat::Depth, (SIDE, SIDE)).ok();
        }
        while self.imagery.views.len() < views.len() {
            self.imagery.views.push(self.view_binding.separate_group(memory));
        }
        for (from, group) in views.iter().zip(&self.imagery.views) {
            write_as(&self.gpu.queue, &group.buffer, from, (0, true), &NO_CLIP);
        }
    }
}
#[wasm_bindgen]
impl Engine {
    /// A set of panoramas, a layer of the map: none shown until `setPanorama`, opaque; its id, removed by `removeLayer`
    #[wasm_bindgen(js_name = addPanoramas)]
    pub fn add_panoramas(&mut self) -> u32 {
        self.add_layer(Box::new(PanoramaSet::default()))
    }

    /// Shows a panorama of set `id`, the one it showed before let go of: at `lon`, `lat` (degrees) and `height`
    /// (metres above the ellipsoid), turned by `rotation` (9 numbers, row-major: its frame to east, north, up), its
    /// `cameras` (JSON: the `CameraCalibration`s, as `readPanoramaCalibrations` reads them), a backdrop sphere of
    /// `radius` metres. Its images come after (`setPanoramaImage`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `rotation` holds fewer than 9 numbers or `cameras` are not calibrations
    #[wasm_bindgen(js_name = setPanorama)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_panorama(
        &mut self,
        id: u32,
        lon: f64,
        lat: f64,
        height: f64,
        rotation: &[f64],
        cameras: &str,
        radius: f64,
    ) -> Result<(), crate::host::Error> {
        let cameras: Vec<CameraCalibration> = serde_json::from_str(cameras)
            .map_err(|e| crate::host::Error::from(format!("panorama cameras: {e}").as_str()))?;
        let memory = &self.shared.memory;
        let Some((_, Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id) else {
            return Ok(());
        };
        let Some(set) = (layer.as_mut() as &mut dyn Any).downcast_mut::<PanoramaSet>() else {
            return Ok(());
        };

        set.show(memory, (lon, lat, height), rotation, &cameras, radius)?;
        (self.redraw)();

        Ok(())
    }

    /// The opacity of the panoramas of set `id` (0 to 1)
    #[wasm_bindgen(js_name = setPanoramaOpacity)]
    pub fn set_panorama_opacity(&mut self, id: u32, opacity: f32) {
        if let Some(set) = self.layer_mut::<PanoramaSet>(id) {
            set.set_opacity(opacity);
            (self.redraw)();
        }
    }

    /// Hides the panorama set `id` shows
    #[wasm_bindgen(js_name = clearPanorama)]
    pub fn clear_panorama(&mut self, id: u32) {
        if self.layer_mut::<PanoramaSet>(id).is_some_and(PanoramaSet::clear) {
            (self.redraw)();
        }
    }

    /// An image in the scene, a layer of the map: thrown from no camera yet (nothing drawn) until its place is set
    /// (`setSceneImagePlace`), opaque, its image copied after (`setSceneImageFrame`); its id, removed by `removeLayer`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a projector's depth passes the GPU's largest texture
    #[wasm_bindgen(js_name = addSceneImage)]
    pub fn add_scene_image(&mut self) -> Result<u32, crate::host::Error> {
        let image = SceneImage::new(&self.shared.memory).map_err(|e| crate::host::Error::from(e.as_str()))?;

        Ok(self.add_layer(Box::new(image)))
    }

    /// Moves an image in the scene: to `place` (`PagePlace` as JSON: `{"camera": …}`, thrown from a camera, its
    /// metadata's cameras let go of, or `{"corners": …}`, laid on a quad); from a camera to a quad or back, its image
    /// copied again after (`setSceneImageFrame`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `place` is not a place
    #[wasm_bindgen(js_name = setSceneImagePlace)]
    pub fn set_scene_image_place(&mut self, id: u32, place: &str) -> Result<(), crate::host::Error> {
        let place = page_place(place)?;
        let memory = &self.shared.memory;
        let Some((_, Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id) else {
            return Ok(());
        };
        let Some(image) = (layer.as_mut() as &mut dyn Any).downcast_mut::<SceneImage>() else {
            return Ok(());
        };

        image
            .set_place(memory, place)
            .map_err(|e| crate::host::Error::from(e.as_str()))?;
        self.place_projector(id, |_| {});

        Ok(())
    }

    /// The opacity of an image in the scene, 0 to 1
    #[wasm_bindgen(js_name = setSceneImageOpacity)]
    pub fn set_scene_image_opacity(&mut self, id: u32, opacity: f32) {
        if let Some(image) = self.layer_mut::<SceneImage>(id) {
            image.set_opacity(opacity);
            (self.redraw)();
        }
    }

    /// A drone video's metadata (MISB ST 0601: the video's own MPEG-TS file or a stream of KLV packets alone), read
    /// here once, an image thrown from a camera taking its camera from it at each time of the video
    /// (`setSceneImageTime`); no packet read: its own camera again
    #[wasm_bindgen(js_name = setSceneImageKlv)]
    pub fn set_scene_image_klv(&mut self, id: u32, bytes: &[u8]) {
        let frames = klv::parse(bytes);

        self.place_projector(id, |image| image.set_klv(frames));
    }

    /// The packets read from an image's metadata (`setSceneImageKlv`) as JSON, in the order of their times; none
    /// without a packet
    #[wasm_bindgen(js_name = sceneImagePackets)]
    #[must_use]
    pub fn scene_image_packets(&self, id: u32) -> Option<String> {
        let frames = self.layer::<SceneImage>(id)?.klv();

        if frames.is_empty() {
            return None;
        }

        // Numbers and texts only: their JSON is always written
        serde_json::to_string(frames).ok()
    }

    /// The time of a video thrown from a camera shown (seconds), its camera then taken from its metadata
    /// (`setSceneImageKlv`)
    #[wasm_bindgen(js_name = setSceneImageTime)]
    pub fn set_scene_image_time(&mut self, id: u32, time: f64) {
        self.place_projector(id, |image| image.set_time(time));
    }
}

/// The export taking the host's image (`host::Image`): an `ImageBitmap` in a browser, decoded pixels natively
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// The image of camera `index` of the panorama set `id` shows (the images sharing the size of the first), which
    /// the engine takes (closes once copied)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setPanoramaImage))]
    pub fn set_panorama_image(&mut self, id: u32, index: usize, image: crate::host::Image) {
        // The set found in the layers directly, the GPU's memory borrowed beside it
        let set = self.map.layers.iter_mut().find_map(|(i, slot)| match slot {
            Slot::Layer(layer) if i == id => (layer.as_mut() as &mut dyn Any).downcast_mut::<PanoramaSet>(),
            _ => None,
        });
        let Some(set) = set else {
            image.close();
            return;
        };

        match set.set_image(&self.shared.memory, index, image.source(), image.size()) {
            Ok(true) => {
                self.copied_images.push(image);
                (self.redraw)();
            }
            Ok(false) => image.close(),
            Err(message) => {
                image.close();
                crate::host::warn(&format!("panorama image {index}: {message}"));
            }
        }
    }
}

impl Engine {
    /// Copies `source`, `size` texels, as the image an image in the scene `id` shows: a projector's angle of view up,
    /// where its camera does not give it, then from the image's width and height
    fn copy_scene_image(&mut self, id: u32, source: isard_rhi::memory::ImageSource<'_>, size: (u32, u32)) {
        let memory = &self.shared.memory;
        let Some((_, Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id) else {
            return;
        };
        let Some(image) = (layer.as_mut() as &mut dyn Any).downcast_mut::<SceneImage>() else {
            return;
        };

        match image.copy(memory, source, size) {
            // A projector's angle of view up follows its image's width and height
            Ok(true) => self.place_projector(id, |_| {}),
            Ok(false) => (self.redraw)(),
            Err(message) => crate::host::warn(&format!("projected image: {message}")),
        }
    }
}

/// The native export: a decoded image (a photo, a video's current frame)
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// The image an image in the scene shows, copied now: a photo, or a video's current frame (called again at each
    /// new one)
    pub fn set_scene_image_frame(&mut self, id: u32, image: &crate::host::Image) {
        self.copy_scene_image(id, image.source(), image.size());
    }
}

/// The web adapter's export: a video's frames, or an image, of the page
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The image an image in the scene shows, copied now: a video, or a canvas holding its frame (its current frame:
    /// called again at each new one), or an image bitmap
    #[wasm_bindgen(js_name = setSceneImageFrame)]
    pub fn set_scene_image_frame(
        &mut self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "HTMLVideoElement | HTMLCanvasElement | ImageBitmap")] image: &JsValue,
    ) {
        use isard_rhi::memory::ImageSource;
        use wasm_bindgen::JsCast;

        let source = if let Some(video) = image.dyn_ref::<web_sys::HtmlVideoElement>() {
            ImageSource::Video(video)
        } else if let Some(canvas) = image.dyn_ref::<web_sys::HtmlCanvasElement>() {
            ImageSource::Canvas(canvas)
        } else if let Some(bitmap) = image.dyn_ref::<web_sys::ImageBitmap>() {
            ImageSource::Bitmap(bitmap)
        } else {
            return;
        };

        // Nothing before a video's first frame
        if let Some(size) = source.size().filter(|&(w, h)| w > 0 && h > 0) {
            self.copy_scene_image(id, source, size);
        }
    }
}
