//! The images in the scene the page sets through the engine: a panorama (`setPanorama`), projectors (`addProjector`,
//! their camera given as JSON or taken from a drone video's metadata at its time), quads (`addQuad`). What they are and where they stand is
//! `isard_layers::imagery` (a panorama's settings and cameras, a projector's eye and view); their drawing is
//! `isard_graphic_engine::renderer::projections`, its lists encoded in the frame's overlays like any other list. Here
//! only the page's numbers read, each frame's numbers handed over, and the projectors' depths of the solid scene drawn
//! (the relief round them within their range, `Solid::Observed`, as for a viewshed's observers).

use crate::engine::Engine;
use crate::engine::timing::{FrameParts, Part};
use crate::host::DecodedImage;
use crate::layer::Encode;
use crate::render::shared::view::{NO_CLIP, ViewGroup, write_as};
use glam::{DVec2, DVec3};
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
use wasm_bindgen::prelude::*;

/// A projector set by the page: its camera (given, or at the video's time from its metadata), where it stands and looks
/// then, its image on the GPU, the view its depth is drawn with and, this frame, that view
struct ProjectorSlot {
    id: u32,
    /// None: thrown from nowhere, nothing drawn (a drone video's before its metadata is read)
    camera: Option<ProjectorCamera>,
    /// A drone video's metadata (`setProjectorKlv`): the camera at `time` (seconds of the video) taken from it
    klv: Vec<KlvFrame>,
    time: f64,
    /// The image's width and height (pixels), once copied: the angle of view up where the camera does not give it
    size: Option<(u32, u32)>,
    projector: Projector,
    opacity: f32,
    image: ProjectorImage,
    view: ViewGroup,
    from: Option<View>,
}

/// A quad set by the page: its corners (longitude, latitude in degrees, metres above the ground under its middle), its
/// image on the GPU
struct QuadSlot {
    id: u32,
    corners: [DVec3; 4],
    opacity: f32,
    image: QuadImage,
}

/// The panorama, the projectors and the quads the page set
#[derive(Default)]
pub(in crate::engine) struct Imagery {
    panorama: Option<(Settings, PanoramaImages)>,
    projectors: Vec<ProjectorSlot>,
    quads: Vec<QuadSlot>,
    /// The next projector's or quad's id
    next: u32,
    /// The depth the projectors' depths of the scene are drawn with in turn
    projector_depth: Option<Image>,
}

impl Imagery {
    /// Whether the camera's depth of the solid scene is read: a panorama with an image, a projector with one
    pub(in crate::engine) fn wants_scene_depth(&self) -> bool {
        self.panorama.as_ref().is_some_and(|(_, images)| images.shown())
            || self.projectors.iter().any(|p| p.image.shown())
    }

    /// Where the projectors throwing an image stand, and how far
    pub(in crate::engine) fn observers(&self) -> impl Iterator<Item = &Observer> {
        self.projectors
            .iter()
            .filter(|p| p.image.shown())
            .map(|p| &p.projector.observer)
    }

    /// The lists laid over the frame, in turn: the quads' (behind what stands before them), then, after the lines of
    /// sight, over the scene, the panorama's and the projectors'
    pub(in crate::engine) fn quads(&self) -> impl Iterator<Item = Listed<'_>> {
        self.quads.iter().filter(|q| q.image.shown()).map(|q| q.image.listed())
    }

    pub(in crate::engine) fn panorama(&self) -> Option<Listed<'_>> {
        self.panorama.iter().find(|(_, p)| p.shown()).map(|(_, p)| p.listed())
    }

    pub(in crate::engine) fn projectors(&self) -> impl Iterator<Item = Listed<'_>> {
        self.shown_projectors().map(|p| p.image.listed())
    }

    /// The projectors with an image and a view this frame, those drawn
    fn shown_projectors(&self) -> impl Iterator<Item = &ProjectorSlot> {
        self.projectors.iter().filter(|p| p.image.shown() && p.from.is_some())
    }
}

/// The page's quad corners (`QuadCorners` as JSON): from the image's top left, clockwise, each its longitude, latitude
/// and metres above the ground (0 where left out)
fn corners(corners: &str) -> Result<[DVec3; 4], crate::host::Error> {
    let corners: Vec<Vec<f64>> =
        serde_json::from_str(corners).map_err(|e| crate::host::Error::from(format!("quad corners: {e}").as_str()))?;
    let at = |k: usize, i: usize| corners.get(k).and_then(|c| c.get(i)).copied().unwrap_or(0.0);

    Ok(std::array::from_fn(|k| {
        DVec3::new(at(k, 0), at(k, 1).clamp(-85.0, 85.0), at(k, 2))
    }))
}

impl Engine {
    /// Where projector `id` stands and looks, from its camera or, for a drone video, its metadata at its time (aimed at
    /// the relief the map has loaded); drawn again
    fn place_projector(&mut self, id: u32, change: impl FnOnce(&mut ProjectorSlot)) {
        let Some(i) = self.imagery.projectors.iter().position(|p| p.id == id) else {
            return;
        };
        let slot = &mut self.imagery.projectors[i];

        change(slot);

        let slot = &self.imagery.projectors[i];
        let camera = if slot.klv.is_empty() {
            slot.camera.unwrap_or(ProjectorCamera::NOWHERE)
        } else {
            let ground = |[lon, lat]: [f64; 2]| self.map.elevation_at(lon, lat);

            klv::camera_at(&slot.klv, slot.time, Some(&ground)).unwrap_or(ProjectorCamera::NOWHERE)
        };
        let projector = Projector::from_camera(&camera, slot.size);

        self.imagery.projectors[i].projector = projector;
        (self.redraw)();
    }

    /// The images' frame seen from `view` on a canvas of `size` (device pixels): the quads' corners in its local frame;
    /// with the camera's depth of the solid scene (`camera_depth`), the panorama's and the projectors' uniforms, the
    /// projectors' eyes and views
    pub(in crate::engine) fn prepare_imagery(&mut self, view: &View, size: (u32, u32), camera_depth: Option<Object>) {
        let mut imagery = std::mem::take(&mut self.imagery);
        let memory = &self.shared.memory;

        for quad in &mut imagery.quads {
            let middle = quad.corners.iter().fold(DVec2::ZERO, |sum, c| sum + c.truncate()) / 4.0;
            let ground = self
                .relief_at(isard_geodesy::crs::mercator(middle.x, middle.y))
                .unwrap_or(0.0);
            let local = quad.corners.map(|c| view.geodetic(DVec3::new(c.x, c.y, ground + c.z)));

            quad.image.prepare(memory, local, quad.opacity);
        }
        if let Some(camera_depth) = camera_depth {
            if let Some((settings, images)) = &mut imagery.panorama {
                let street = self.map.nav.camera.first_person.is_some();

                let mut cameras = Vec::with_capacity(settings.cameras.len());

                images.prepare(
                    memory,
                    &panorama_frame(settings, &mut cameras, (view, size, street), camera_depth),
                );
            }
            if imagery.projector_depth.is_none() && imagery.projectors.iter().any(|p| p.image.shown()) {
                imagery.projector_depth = memory.target(TargetFormat::Depth, (SIDE, SIDE)).ok();
            }

            let flat = self.map.terrain.is_none() && view.globe.factor <= 0.0;

            for slot in imagery.projectors.iter_mut().filter(|p| p.image.shown()) {
                let observer = &slot.projector.observer;
                let ground = self.relief_at(isard_geodesy::crs::mercator(observer.position.x, observer.position.y));
                let eye = slot.projector.eye(view, ground.unwrap_or(0.0));
                let from = slot.projector.view(view, &eye);

                write_as(&self.gpu.queue, &slot.view.buffer, &from, (0, true), &NO_CLIP);
                slot.image.prepare(
                    memory,
                    &ProjectorFrame {
                        inverse: view.inverse,
                        view_proj: from.view_proj,
                        eye: eye.eye,
                        flat,
                        reach: (eye.range, eye.near, eye.far, eye.per_metre),
                        canvas: size,
                        opacity: slot.opacity,
                        camera_depth,
                    },
                );
                slot.from = Some(from);
            }
        }
        self.imagery = imagery;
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

        for slot in self.imagery.shown_projectors() {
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
    /// Shows a panorama: at `lon`, `lat` (degrees) and `height` (metres above the ellipsoid), turned by `rotation`
    /// (9 numbers, row-major: its frame to east, north, up), its `cameras` (JSON: the `CameraCalibration`s, as
    /// `readPanoramaCalibrations` reads them), a backdrop sphere of `radius` metres, at `opacity`. Its images come
    /// after (`setPanoramaImage`)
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
        lon: f64,
        lat: f64,
        height: f64,
        rotation: &[f64],
        cameras: &str,
        radius: f64,
        opacity: f32,
    ) -> Result<(), crate::host::Error> {
        let cameras: Vec<CameraCalibration> = serde_json::from_str(cameras)
            .map_err(|e| crate::host::Error::from(format!("panorama cameras: {e}").as_str()))?;
        let settings = Settings::new((lon, lat, height), rotation, &cameras, radius, opacity)?;
        let images = PanoramaImages::new(&self.shared.memory, settings.cameras.len());

        self.imagery.panorama = Some((settings, images));
        (self.redraw)();

        Ok(())
    }

    /// Removes the panorama
    #[wasm_bindgen(js_name = clearPanorama)]
    pub fn clear_panorama(&mut self) {
        if self.imagery.panorama.take().is_some() {
            (self.redraw)();
        }
    }

    /// A projector throwing an image onto the scene (`setProjectorImage`) from `camera` (a `ProjectorCamera` as JSON;
    /// `null` for none yet, a drone video's taken from its metadata: `setProjectorKlv`) at `opacity`; its id
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `camera` is not a camera, or when its depth passes the GPU's largest texture
    #[wasm_bindgen(js_name = addProjector)]
    pub fn add_projector(&mut self, camera: &str, opacity: f32) -> Result<u32, crate::host::Error> {
        let camera = page_camera(camera)?;
        let id = self.imagery.next;

        self.imagery.next += 1;
        self.imagery.projectors.push(ProjectorSlot {
            id,
            camera,
            klv: Vec::new(),
            time: 0.0,
            size: None,
            projector: Projector::from_camera(&camera.unwrap_or(ProjectorCamera::NOWHERE), None),
            opacity: opacity.clamp(0.0, 1.0),
            image: ProjectorImage::new(&self.shared.memory).map_err(|e| crate::host::Error::from(e.as_str()))?,
            view: self.view_binding.separate_group(&self.shared.memory),
            from: None,
        });

        Ok(id)
    }

    /// Moves a projector, or changes its angles or opacity (as `addProjector`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `camera` is not a camera
    #[wasm_bindgen(js_name = setProjector)]
    pub fn set_projector(&mut self, id: u32, camera: &str, opacity: f32) -> Result<(), crate::host::Error> {
        let camera = page_camera(camera)?;

        self.place_projector(id, |slot| {
            slot.camera = camera;
            slot.opacity = opacity.clamp(0.0, 1.0);
        });

        Ok(())
    }

    /// A drone video's metadata (`parseKlv`'s packets as JSON) a projector takes its camera from at each time of the
    /// video (`setProjectorTime`); none: its own camera again
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `frames` are not packets
    #[wasm_bindgen(js_name = setProjectorKlv)]
    pub fn set_projector_klv(&mut self, id: u32, frames: &str) -> Result<(), crate::host::Error> {
        let frames: Vec<KlvFrame> =
            serde_json::from_str(frames).map_err(|e| crate::host::Error::from(e.to_string().as_str()))?;

        self.place_projector(id, |slot| slot.klv = frames);

        Ok(())
    }

    /// The time of a projector's video shown (seconds), its camera then taken from its metadata (`setProjectorKlv`)
    #[wasm_bindgen(js_name = setProjectorTime)]
    pub fn set_projector_time(&mut self, id: u32, time: f64) {
        self.place_projector(id, |slot| slot.time = time);
    }

    /// Removes a projector
    #[wasm_bindgen(js_name = removeProjector)]
    pub fn remove_projector(&mut self, id: u32) {
        self.imagery.projectors.retain(|p| p.id != id);
        (self.redraw)();
    }

    /// A quad showing an image (`setQuadImage`) on `corners` (`QuadCorners` as JSON: longitude, latitude in degrees and
    /// metres above the ground under its middle of each corner, from the image's top left, clockwise) at `opacity`;
    /// its id
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `corners` are not corners
    #[wasm_bindgen(js_name = addQuad)]
    pub fn add_quad(&mut self, corners: &str, opacity: f32) -> Result<u32, crate::host::Error> {
        let corners = self::corners(corners)?;
        let id = self.imagery.next;

        self.imagery.next += 1;
        self.imagery.quads.push(QuadSlot {
            id,
            corners,
            opacity: opacity.clamp(0.0, 1.0),
            image: QuadImage::new(&self.shared.memory),
        });

        Ok(id)
    }

    /// Moves a quad's corners, or changes its opacity (as `addQuad`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `corners` are not corners
    #[wasm_bindgen(js_name = setQuad)]
    pub fn set_quad(&mut self, id: u32, corners: &str, opacity: f32) -> Result<(), crate::host::Error> {
        let corners = self::corners(corners)?;

        if let Some(slot) = self.imagery.quads.iter_mut().find(|q| q.id == id) {
            slot.corners = corners;
            slot.opacity = opacity.clamp(0.0, 1.0);
            (self.redraw)();
        }

        Ok(())
    }

    /// Removes a quad
    #[wasm_bindgen(js_name = removeQuad)]
    pub fn remove_quad(&mut self, id: u32) {
        self.imagery.quads.retain(|q| q.id != id);
        (self.redraw)();
    }
}

/// The export taking the host's image (`host::Image`): an `ImageBitmap` in a browser, decoded pixels natively
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// The image of camera `index` of the panorama (the images sharing the size of the first), which the engine takes
    /// (closes once copied)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setPanoramaImage))]
    pub fn set_panorama_image(&mut self, index: usize, image: crate::host::Image) {
        let Some((_, images)) = &mut self.imagery.panorama else {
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
    /// The image a projector throws, copied now: a video, or a canvas holding its frame (its current frame: called again
    /// at each new one), or an image bitmap
    #[wasm_bindgen(js_name = setProjectorImage)]
    pub fn set_projector_image(
        &mut self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "HTMLVideoElement | HTMLCanvasElement | ImageBitmap")] image: &JsValue,
    ) {
        let Some(slot) = self.imagery.projectors.iter_mut().find(|p| p.id == id) else {
            return;
        };
        let Some(size) = copy_page_image(&self.shared.memory, image, |gpu, source, size| {
            slot.image.set_image(gpu, source, size)
        }) else {
            return;
        };

        // Its angle of view up, where the camera does not give it, from the image's width and height
        if slot.size == Some(size) {
            (self.redraw)();
        } else {
            self.place_projector(id, |slot| slot.size = Some(size));
        }
    }

    /// The image a quad shows, copied now (as `setProjectorImage`)
    #[wasm_bindgen(js_name = setQuadImage)]
    pub fn set_quad_image(
        &mut self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "HTMLVideoElement | HTMLCanvasElement | ImageBitmap")] image: &JsValue,
    ) {
        if let Some(slot) = self.imagery.quads.iter_mut().find(|q| q.id == id)
            && copy_page_image(&self.shared.memory, image, |gpu, source, size| {
                slot.image.set_image(gpu, source, size)
            })
            .is_some()
        {
            (self.redraw)();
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

/// The page's camera (`ProjectorCamera` as JSON, `null` for none)
fn page_camera(camera: &str) -> Result<Option<ProjectorCamera>, crate::host::Error> {
    serde_json::from_str(camera).map_err(|e| crate::host::Error::from(format!("projector camera: {e}").as_str()))
}
