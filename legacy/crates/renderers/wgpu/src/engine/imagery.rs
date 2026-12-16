//! The images in the scene the page sets through the engine, each a layer of the map (removed by `removeLayer`): a set of
//! panoramas, one shown at a time (`addPanoramas`, `setPanorama`), and the videos and photos in the scene
//! (`addSceneImage`): thrown from a camera (a projector,
//! its camera given as JSON or taken from a drone video's metadata at its time) or laid on a quad. What they are and
//! where they stand is `isard_layers::imagery` (a panorama's settings and cameras, a projector's eye and view); their
//! drawing is `isard_graphic_engine::renderer::projections`, its lists encoded in the frame's overlays like any other
//! list. Here only the page's numbers read, each frame's numbers handed over, and the projectors' depths of the solid
//! scene drawn (the relief round them within their range, `Solid::Observed`, as for a viewshed's observers).

use crate::engine::Engine;
use crate::engine::timing::{FrameParts, Part};
use crate::host::DecodedImage;
use crate::layer::{Encode, Frame, Layer};
use crate::render::shared::view::{NO_CLIP, ViewGroup, write_as};
use glam::{DVec2, DVec3};
use isard_engine::map::Slot;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::projections::panorama::{CameraFrame, PanoramaFrame, PanoramaImages};
use isard_graphic_engine::renderer::projections::projectors::{ProjectorFrame, ProjectorImage, SIDE};
use isard_graphic_engine::renderer::projections::quads::QuadImage;
use isard_layers::imagery::klv::{self, KlvFrame};
use isard_layers::imagery::panorama::{REACH_FROM_ABOVE, Settings};
use isard_layers::imagery::projector::{Projector, ProjectorCamera};
use isard_layers::imagery::read::CameraCalibration;
use isard_map::camera::View;
use isard_map::camera::observer::Observer;
use isard_rhi::encode::Commands as _;
use isard_rhi::memory::{Gpu as _, Image, Object, TargetFormat};
use isard_rhi::wgpu::encode::WgpuCommands;
use std::any::Any;
use wasm_bindgen::prelude::*;

/// A video or a photo in the scene, a layer of the map: where it stands (thrown from a camera, or laid on a quad) and
/// its opacity. It draws nothing through the layers' passes: the frame's overlays draw it (`scene_quads`,
/// `scene_projectors`)
pub(in crate::engine) struct SceneImage {
    place: Place,
    opacity: f32,
}

/// Where an image in the scene stands, and its image on the GPU
enum Place {
    Projector(Box<ProjectorPlace>),
    Quad(QuadPlace),
}

/// An image thrown from a camera: its camera (given, or at the video's time from its metadata), where it stands and
/// looks then, its image on the GPU, the view its depth is drawn with and, this frame, that view
struct ProjectorPlace {
    /// None: thrown from nowhere, nothing drawn (a drone video's before its metadata is read)
    camera: Option<ProjectorCamera>,
    /// A drone video's metadata (`setSceneImageKlv`): the camera at `time` (seconds of the video) taken from it
    klv: Vec<KlvFrame>,
    time: f64,
    /// The image's width and height (pixels), once copied: the angle of view up where the camera does not give it
    size: Option<(u32, u32)>,
    projector: Projector,
    image: ProjectorImage,
    view: ViewGroup,
    from: Option<View>,
}

/// An image laid on a quad: its corners (longitude, latitude in degrees, metres above the ground under its middle),
/// its image on the GPU
struct QuadPlace {
    corners: [DVec3; 4],
    image: QuadImage,
}

/// Where the page puts an image in the scene, as JSON: `{"camera": ProjectorCamera | null}` (null: none yet, a drone
/// video's taken from its metadata) or `{"corners": QuadCorners}`
enum PagePlace {
    Camera(Option<ProjectorCamera>),
    Corners(Vec<Vec<f64>>),
}

impl isard_map::map::layers::Layer for SceneImage {}

impl isard_engine::layer::LayerState for SceneImage {
    fn repeats(&self) -> bool {
        false
    }
}

impl Layer for SceneImage {
    fn prepare(&mut self, _frame: &Frame) -> bool {
        false
    }
}

impl SceneImage {
    fn projector(&self) -> Option<&ProjectorPlace> {
        match &self.place {
            Place::Projector(projector) => Some(projector),
            Place::Quad(_) => None,
        }
    }

    fn projector_mut(&mut self) -> Option<&mut ProjectorPlace> {
        match &mut self.place {
            Place::Projector(projector) => Some(projector),
            Place::Quad(_) => None,
        }
    }
}

/// A set of panoramas, a layer of the map: the panorama the page shows of it, if one, and its opacity. It draws nothing
/// through the layers' passes: the frame's overlays draw it (`scene_panoramas`)
pub(in crate::engine) struct PanoramaSet {
    shown: Option<(Settings, PanoramaImages)>,
    opacity: f32,
}

impl isard_map::map::layers::Layer for PanoramaSet {}

impl isard_engine::layer::LayerState for PanoramaSet {
    fn repeats(&self) -> bool {
        false
    }
}

impl Layer for PanoramaSet {
    fn prepare(&mut self, _frame: &Frame) -> bool {
        false
    }
}

/// The depth the projectors' depths of the scene are drawn with in turn
#[derive(Default)]
pub(in crate::engine) struct Imagery {
    projector_depth: Option<Image>,
}

/// The page's quad corners (`QuadCorners`): from the image's top left, clockwise, each its longitude, latitude and
/// metres above the ground (0 where left out)
fn corners(corners: &[Vec<f64>]) -> [DVec3; 4] {
    let at = |k: usize, i: usize| corners.get(k).and_then(|c| c.get(i)).copied().unwrap_or(0.0);

    std::array::from_fn(|k| DVec3::new(at(k, 0), at(k, 1).clamp(-85.0, 85.0), at(k, 2)))
}

/// The page's place of an image in the scene (`PagePlace` as JSON)
fn page_place(place: &str) -> Result<PagePlace, crate::host::Error> {
    let error = |e: serde_json::Error| crate::host::Error::from(format!("image in the scene: {e}").as_str());
    let mut place: serde_json::Value = serde_json::from_str(place).map_err(error)?;

    if let Some(corners) = place.get_mut("corners") {
        return Ok(PagePlace::Corners(
            serde_json::from_value(corners.take()).map_err(error)?,
        ));
    }

    let camera = place.get_mut("camera").map(serde_json::Value::take).unwrap_or_default();

    Ok(PagePlace::Camera(serde_json::from_value(camera).map_err(error)?))
}

impl Engine {
    /// The images in the scene, the layers of the map that are
    fn scene_images(&self) -> impl Iterator<Item = &SceneImage> {
        self.map.layers.iter().filter_map(|(_, slot)| match slot {
            Slot::Layer(layer) => (layer.as_ref() as &dyn Any).downcast_ref::<SceneImage>(),
            Slot::Raster(_) => None,
        })
    }

    /// The panoramas shown with an image, of the sets of panoramas that are layers of the map
    fn shown_panoramas(&self) -> impl Iterator<Item = &PanoramaImages> {
        self.map
            .layers
            .iter()
            .filter_map(|(_, slot)| match slot {
                Slot::Layer(layer) => (layer.as_ref() as &dyn Any).downcast_ref::<PanoramaSet>(),
                Slot::Raster(_) => None,
            })
            .filter_map(|set| set.shown.as_ref().map(|(_, images)| images))
            .filter(|images| images.shown())
    }

    /// The projectors with an image and a view this frame, those drawn
    fn shown_projectors(&self) -> impl Iterator<Item = &ProjectorPlace> {
        self.scene_images()
            .filter_map(SceneImage::projector)
            .filter(|p| p.image.shown() && p.from.is_some())
    }

    /// Whether the camera's depth of the solid scene is read: a panorama with an image, a projector with one
    pub(in crate::engine) fn imagery_wants_scene_depth(&self) -> bool {
        self.shown_panoramas().next().is_some()
            || self
                .scene_images()
                .filter_map(SceneImage::projector)
                .any(|p| p.image.shown())
    }

    /// Where the projectors throwing an image stand, and how far
    pub(in crate::engine) fn projector_observers(&self) -> impl Iterator<Item = &Observer> {
        self.scene_images()
            .filter_map(SceneImage::projector)
            .filter(|p| p.image.shown())
            .map(|p| &p.projector.observer)
    }

    /// The lists laid over the frame, in turn: the quads' (behind what stands before them), then, after the lines of
    /// sight, over the scene, the panorama's and the projectors'
    pub(in crate::engine) fn scene_quads(&self) -> impl Iterator<Item = Listed<'_>> {
        self.scene_images().filter_map(|image| match &image.place {
            Place::Quad(quad) if quad.image.shown() => Some(quad.image.listed()),
            _ => None,
        })
    }

    pub(in crate::engine) fn scene_panoramas(&self) -> impl Iterator<Item = Listed<'_>> {
        self.shown_panoramas().map(PanoramaImages::listed)
    }

    pub(in crate::engine) fn scene_projectors(&self) -> impl Iterator<Item = Listed<'_>> {
        self.shown_projectors().map(|p| p.image.listed())
    }

    /// Where the projector of image `id` stands and looks, from its camera or, for a drone video, its metadata at its
    /// time (aimed at the relief the map has loaded); drawn again
    fn place_projector(&mut self, id: u32, change: impl FnOnce(&mut ProjectorPlace)) {
        let Some(slot) = self.layer_mut::<SceneImage>(id).and_then(SceneImage::projector_mut) else {
            return;
        };

        change(slot);

        let Some(slot) = self.layer::<SceneImage>(id).and_then(SceneImage::projector) else {
            return;
        };
        let camera = if slot.klv.is_empty() {
            slot.camera.unwrap_or(ProjectorCamera::NOWHERE)
        } else {
            let ground = |[lon, lat]: [f64; 2]| self.map.elevation_at(lon, lat);

            klv::camera_at(&slot.klv, slot.time, Some(&ground)).unwrap_or(ProjectorCamera::NOWHERE)
        };
        let projector = Projector::from_camera(&camera, slot.size);

        if let Some(slot) = self.layer_mut::<SceneImage>(id).and_then(SceneImage::projector_mut) {
            slot.projector = projector;
        }
        (self.redraw)();
    }

    /// A projector's place from the page's camera, its image on the GPU
    fn projector_place(&self, camera: Option<ProjectorCamera>) -> Result<Place, crate::host::Error> {
        Ok(Place::Projector(Box::new(ProjectorPlace {
            camera,
            klv: Vec::new(),
            time: 0.0,
            size: None,
            projector: Projector::from_camera(&camera.unwrap_or(ProjectorCamera::NOWHERE), None),
            image: ProjectorImage::new(&self.shared.memory).map_err(|e| crate::host::Error::from(e.as_str()))?,
            view: self.view_binding.separate_group(&self.shared.memory),
            from: None,
        })))
    }

    /// The images' frame seen from `view` on a canvas of `size` (device pixels): the quads' corners in its local frame;
    /// with the camera's depth of the solid scene (`camera_depth`), the panorama's and the projectors' uniforms, the
    /// projectors' eyes and views
    pub(in crate::engine) fn prepare_imagery(&mut self, view: &View, size: (u32, u32), camera_depth: Option<Object>) {
        // The ground under each image (a quad's middle, a projector's place), read before the images are changed
        let grounds: Vec<(u32, Option<f64>)> = self
            .map
            .layers
            .iter()
            .filter_map(|(id, slot)| match slot {
                Slot::Layer(layer) => (layer.as_ref() as &dyn Any)
                    .downcast_ref::<SceneImage>()
                    .map(|image| (*id, image)),
                Slot::Raster(_) => None,
            })
            .map(|(id, image)| {
                let at = match &image.place {
                    Place::Quad(quad) => quad.corners.iter().fold(DVec2::ZERO, |sum, c| sum + c.truncate()) / 4.0,
                    Place::Projector(p) => p.projector.observer.position,
                };

                (id, self.relief_at(isard_geodesy::crs::mercator(at.x, at.y)))
            })
            .collect();
        let street = self.map.nav.camera.first_person.is_some();
        let flat = self.map.terrain.is_none() && view.globe.factor <= 0.0;
        let memory = &self.shared.memory;

        if let Some(camera_depth) = camera_depth {
            let mut cameras = Vec::new();

            for (_, slot) in self.map.layers.iter_mut() {
                if let Slot::Layer(layer) = slot
                    && let Some(set) = (layer.as_mut() as &mut dyn Any).downcast_mut::<PanoramaSet>()
                    && let Some((settings, images)) = &mut set.shown
                {
                    images.prepare(
                        memory,
                        &panorama_frame(settings, &mut cameras, (view, size, street), camera_depth),
                    );
                }
            }
        }
        if camera_depth.is_some()
            && self.imagery.projector_depth.is_none()
            && grounds.iter().any(|(id, _)| {
                self.layer::<SceneImage>(*id)
                    .and_then(SceneImage::projector)
                    .is_some_and(|p| p.image.shown())
            })
        {
            self.imagery.projector_depth = memory.target(TargetFormat::Depth, (SIDE, SIDE)).ok();
        }
        for (id, ground) in grounds {
            let queue = &self.gpu.queue;
            let Some((_, Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id) else {
                continue;
            };
            let Some(image) = (layer.as_mut() as &mut dyn Any).downcast_mut::<SceneImage>() else {
                continue;
            };
            let opacity = image.opacity;

            match &mut image.place {
                Place::Quad(quad) => {
                    let ground = ground.unwrap_or(0.0);
                    let local = quad.corners.map(|c| view.geodetic(DVec3::new(c.x, c.y, ground + c.z)));

                    quad.image.prepare(memory, local, opacity);
                }
                Place::Projector(slot) => {
                    let Some(camera_depth) = camera_depth.filter(|_| slot.image.shown()) else {
                        continue;
                    };
                    let eye = slot.projector.eye(view, ground.unwrap_or(0.0));
                    let from = slot.projector.view(view, &eye);

                    write_as(queue, &slot.view.buffer, &from, (0, true), &NO_CLIP);
                    slot.image.prepare(
                        memory,
                        &ProjectorFrame {
                            inverse: view.inverse,
                            view_proj: from.view_proj,
                            eye: eye.eye,
                            flat,
                            reach: (eye.range, eye.near, eye.far, eye.per_metre),
                            canvas: size,
                            opacity,
                            camera_depth,
                        },
                    );
                    slot.from = Some(from);
                }
            }
        }
    }

    /// Records each projector's depth of the solid scene, before the frame's pass
    pub(in crate::engine) fn encode_projectors(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut FrameParts>,
    ) {
        let Some(depth) = &self.imagery.projector_depth else {
            return;
        };

        for slot in self.shown_projectors() {
            let Some(view) = &slot.from else {
                continue;
            };
            let target = slot.image.depth_target(depth);
            let mut commands = WgpuCommands::new(encoder, (&self.shared.memory, &self.shared.backend));
            let encode = Encode {
                view,
                view_group: &slot.view.group,
                view_uniforms: &slot.view.uniforms,
                // The scene as it stands (`NO_CLIP`)
                clipped: false,
                ..*encode
            };

            commands.time_next(parts.as_mut().and_then(|p| p.next(Part::Projectors)));
            // A target freed this frame: nothing drawn into it
            let _drawn = commands.pass(&target.pass(), |pass| {
                self.encode_solid_depth(pass.raw(), &encode, crate::engine::frame::Solid::Observed);
            });
        }
    }
}
/// The panorama's pass's numbers seen from `view` on a canvas of `size`, its cameras into `cameras`; `street`: the
/// camera at street level, the images reaching the backdrop
fn panorama_frame<'a>(
    settings: &Settings,
    cameras: &'a mut Vec<CameraFrame>,
    (view, size, street): (&View, (u32, u32), bool),
    camera_depth: Object,
) -> PanoramaFrame<'a> {
    let per_metre = view.pixels_per_metre(settings.position.y);
    // The panorama's east-north-up frame (metres) in the local frame (pixels), and back
    let enu = view.enu_matrix(settings.position);
    // At street level the images reach the backdrop; from above, the street around the panorama only
    let reach = if street { settings.radius } else { REACH_FROM_ABOVE };
    let matrices = settings.camera_matrices(&enu.inverse());

    cameras.clear();
    cameras.extend(
        settings
            .cameras
            .iter()
            .zip(matrices)
            .map(|(camera, matrix)| CameraFrame {
                matrix,
                intrinsics: camera.intrinsics,
                size: camera.size,
                distortion: camera.distortion,
                limits: camera.limits,
            }),
    );

    PanoramaFrame {
        inverse: view.inverse,
        center: enu.transform_point3(DVec3::ZERO),
        reach: (settings.radius * per_metre, reach * per_metre),
        backdrop: street,
        canvas: size,
        opacity: settings.opacity,
        cameras,
        camera_depth,
    }
}

#[wasm_bindgen]
impl Engine {
    /// A set of panoramas, a layer of the map: none shown until `setPanorama`, opaque; its id, removed by `removeLayer`
    #[wasm_bindgen(js_name = addPanoramas)]
    pub fn add_panoramas(&mut self) -> u32 {
        self.add_layer(Box::new(PanoramaSet {
            shown: None,
            opacity: 1.0,
        }))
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
        let images = PanoramaImages::new(&self.shared.memory, cameras.len());
        let Some(set) = self.layer_mut::<PanoramaSet>(id) else {
            return Ok(());
        };
        let settings = Settings::new((lon, lat, height), rotation, &cameras, radius, set.opacity)?;

        set.shown = Some((settings, images));
        (self.redraw)();

        Ok(())
    }

    /// The opacity of the panoramas of set `id` (0 to 1)
    #[wasm_bindgen(js_name = setPanoramaOpacity)]
    pub fn set_panorama_opacity(&mut self, id: u32, opacity: f32) {
        let Some(set) = self.layer_mut::<PanoramaSet>(id) else {
            return;
        };

        set.opacity = opacity;
        if let Some((settings, _)) = &mut set.shown {
            settings.opacity = opacity;
        }
        (self.redraw)();
    }

    /// Hides the panorama set `id` shows
    #[wasm_bindgen(js_name = clearPanorama)]
    pub fn clear_panorama(&mut self, id: u32) {
        if self
            .layer_mut::<PanoramaSet>(id)
            .and_then(|set| set.shown.take())
            .is_some()
        {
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
        let image = SceneImage {
            place: self.projector_place(None)?,
            opacity: 1.0,
        };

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
        let Some(image) = self.layer::<SceneImage>(id) else {
            return Ok(());
        };

        match (place, &image.place) {
            (PagePlace::Camera(camera), Place::Projector(_)) => {
                self.place_projector(id, |slot| {
                    slot.camera = camera;
                    slot.klv.clear();
                });
            }
            (PagePlace::Camera(camera), Place::Quad(_)) => {
                let place = self.projector_place(camera)?;

                if let Some(image) = self.layer_mut::<SceneImage>(id) {
                    image.place = place;
                }
            }
            (PagePlace::Corners(page), _) => {
                let memory = &self.shared.memory;
                let Some((_, Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id) else {
                    return Ok(());
                };
                let Some(image) = (layer.as_mut() as &mut dyn Any).downcast_mut::<SceneImage>() else {
                    return Ok(());
                };

                match &mut image.place {
                    Place::Quad(quad) => quad.corners = corners(&page),
                    Place::Projector(_) => {
                        image.place = Place::Quad(QuadPlace {
                            corners: corners(&page),
                            image: QuadImage::new(memory),
                        });
                    }
                }
            }
        }
        (self.redraw)();

        Ok(())
    }

    /// The opacity of an image in the scene, 0 to 1
    #[wasm_bindgen(js_name = setSceneImageOpacity)]
    pub fn set_scene_image_opacity(&mut self, id: u32, opacity: f32) {
        if let Some(image) = self.layer_mut::<SceneImage>(id) {
            image.opacity = opacity.clamp(0.0, 1.0);
            (self.redraw)();
        }
    }

    /// A drone video's metadata (`parseKlv`'s packets as JSON) an image thrown from a camera takes its camera from at
    /// each time of the video (`setSceneImageTime`); none: its own camera again
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `frames` are not packets
    #[wasm_bindgen(js_name = setSceneImageKlv)]
    pub fn set_scene_image_klv(&mut self, id: u32, frames: &str) -> Result<(), crate::host::Error> {
        let frames: Vec<KlvFrame> =
            serde_json::from_str(frames).map_err(|e| crate::host::Error::from(e.to_string().as_str()))?;

        self.place_projector(id, |slot| slot.klv = frames);

        Ok(())
    }

    /// The time of a video thrown from a camera shown (seconds), its camera then taken from its metadata
    /// (`setSceneImageKlv`)
    #[wasm_bindgen(js_name = setSceneImageTime)]
    pub fn set_scene_image_time(&mut self, id: u32, time: f64) {
        self.place_projector(id, |slot| slot.time = time);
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
        let shown = self.map.layers.iter_mut().find_map(|(i, slot)| match slot {
            Slot::Layer(layer) if i == id => (layer.as_mut() as &mut dyn Any)
                .downcast_mut::<PanoramaSet>()
                .and_then(|set| set.shown.as_mut()),
            _ => None,
        });
        let Some((_, images)) = shown else {
            image.close();
            return;
        };

        match images.set_image(&self.shared.memory, index, image.source(), image.size()) {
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
        let memory = &self.shared.memory;
        let Some((_, Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id) else {
            return;
        };
        let Some(scene_image) = (layer.as_mut() as &mut dyn Any).downcast_mut::<SceneImage>() else {
            return;
        };
        let size = match &mut scene_image.place {
            Place::Quad(quad) => copy_page_image(memory, image, |gpu, source, size| {
                quad.image.set_image(gpu, source, size)
            })
            .map(|_| None),
            Place::Projector(slot) => copy_page_image(memory, image, |gpu, source, size| {
                slot.image.set_image(gpu, source, size)
            })
            .map(|size| (slot.size != Some(size)).then_some(size)),
        };

        match size {
            // A projector's angle of view up, where the camera does not give it, from the image's width and height
            Some(Some(size)) => self.place_projector(id, |slot| slot.size = Some(size)),
            Some(None) => (self.redraw)(),
            None => {}
        }
    }
}

/// The page's image (a video, a canvas holding its frame, an image bitmap) copied by `copy`; its size if it was (none
/// before a video's first frame)
#[cfg(target_arch = "wasm32")]
fn copy_page_image(
    gpu: &dyn isard_rhi::memory::Gpu,
    image: &JsValue,
    copy: impl FnOnce(&dyn isard_rhi::memory::Gpu, isard_rhi::memory::ImageSource<'_>, (u32, u32)) -> Result<(), String>,
) -> Option<(u32, u32)> {
    use isard_rhi::memory::ImageSource;
    use wasm_bindgen::JsCast;

    let source = if let Some(video) = image.dyn_ref::<web_sys::HtmlVideoElement>() {
        ImageSource::Video(video)
    } else if let Some(canvas) = image.dyn_ref::<web_sys::HtmlCanvasElement>() {
        ImageSource::Canvas(canvas)
    } else {
        ImageSource::Bitmap(image.dyn_ref::<web_sys::ImageBitmap>()?)
    };
    let size = source.size().filter(|&(w, h)| w > 0 && h > 0)?;

    match copy(gpu, source, size) {
        Ok(()) => Some(size),
        Err(message) => {
            crate::host::warn(&format!("projected image: {message}"));
            None
        }
    }
}
