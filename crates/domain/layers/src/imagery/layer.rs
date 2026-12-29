//! The images in the scene, without a GPU API, as both renderers hold them: a set of panoramas showing one at a time
//! (`PanoramaSet`), and a photo or a video's frames thrown from a camera or laid on a quad (`SceneImage`). What they
//! are and where they stand is `crate::imagery` (a panorama's settings and cameras, a projector's eye and view,
//! a drone video's camera at its time); their drawing is `isard_graphic_engine::renderer::projections`, through the
//! GPU's memory port. Here: their state, their part of a frame prepared (`prepare_images`), and what the frame's walk draws of
//! them (`scene_images`: each projector's depth of the solid scene, the images laid over the frame).
//!
//! The web engine (`isard-bindings-engine`'s `imagery`) holds them as layers of the map, the page's calls on them; the
//! native application on Metal holds those its options ask for.

use super::LATITUDE_MAX;
use crate::imagery::klv::{self, KlvFrame};
use crate::imagery::panorama::Settings;
use crate::imagery::projector::{Projector, ProjectorCamera};
use crate::imagery::read::CameraCalibration;
use glam::{DVec2, DVec3};
use isard_geodesy::crs::longitude_near;
use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::frame::SceneImages;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::projections::panorama::PanoramaImages;
use isard_graphic_engine::renderer::projections::projectors::{ProjectorImage, SIDE};
use isard_graphic_engine::renderer::projections::quads::QuadImage;
use isard_map::camera::View;
use isard_map::camera::observer::Observer;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::ground::{AltitudeReference, Relief, ReliefAltitude as _, frame_relief, relief_ground, sea_level};
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_map::navigation::Navigation;
use isard_rhi::memory::{Gpu, Image, ImageSource, Object, TargetFormat};

/// A photo or a video's frames in the scene: where it stands (thrown from a camera, or laid on a quad) and its opacity
pub struct SceneImage {
    place: Place,
    opacity: f32,
}

/// Where an image in the scene stands, and its image on the GPU
enum Place {
    Projector(Box<ProjectorPlace>),
    Quad(QuadPlace),
}

/// An image thrown from a camera: its camera (given, or at the video's time from its metadata), where it stands and
/// looks then, its image on the GPU and, this frame, the view its depth of the solid scene is drawn from
struct ProjectorPlace {
    /// None: thrown from nowhere, nothing drawn (a drone video's before its metadata is read)
    camera: Option<ProjectorCamera>,
    /// A drone video's metadata: the camera at `time` (seconds of the video) taken from it
    klv: Vec<KlvFrame>,
    time: f64,
    /// The image's width and height (pixels), once copied: the angle of view up where the camera does not give it
    size: Option<(u32, u32)>,
    projector: Projector,
    image: ProjectorImage,
    from: Option<View>,
}

/// An image laid on a quad: its corners (longitude, latitude in degrees, metres above the ground under its middle),
/// its image on the GPU
struct QuadPlace {
    corners: [DVec3; 4],
    image: QuadImage,
}

/// Where an image in the scene is put: thrown from a camera (None: none yet, a drone video's taken from its metadata)
/// or laid on a quad (its corners from the image's top left, clockwise: longitude, latitude, metres above the ground)
pub enum NewPlace {
    /// Thrown from a camera
    Camera(Option<ProjectorCamera>),
    /// Laid on a quad
    Corners([DVec3; 4]),
}

impl NewPlace {
    /// Laid on the page's quad corners (`QuadCorners`): from the image's top left, clockwise, each its longitude,
    /// latitude and metres above the ground (0 where left out)
    #[must_use]
    pub fn quad(corners: &[Vec<f64>]) -> Self {
        let at = |k: usize, i: usize| corners.get(k).and_then(|c| c.get(i)).copied().unwrap_or(0.0);

        Self::Corners(std::array::from_fn(|k| {
            DVec3::new(at(k, 0), at(k, 1).clamp(-LATITUDE_MAX, LATITUDE_MAX), at(k, 2))
        }))
    }
}

/// What the images in the scene read of a frame: the camera's view, the canvas (device pixels), whether the scene is
/// flat (no relief, no globe), whether the camera stands in the street (a panorama's reach), the camera's depth of the
/// solid scene (none: the panoramas and the projectors not drawn this frame)
pub struct ImageryFrame<'a> {
    /// The camera's view
    pub view: &'a View,
    /// The canvas (device pixels)
    pub canvas: (u32, u32),
    /// No relief and no globe
    pub flat: bool,
    /// The camera at street level
    pub street: bool,
    /// The camera's depth of the solid scene
    pub camera_depth: Option<Object>,
}

impl SceneImage {
    /// Thrown from no camera yet (nothing drawn), opaque, its image copied after (`copy`)
    ///
    /// # Errors
    ///
    /// When a projector's depth passes the GPU's largest texture
    pub fn new(gpu: &dyn Gpu) -> Result<Self, String> {
        Ok(Self {
            place: projector_place(gpu, None)?,
            opacity: 1.0,
        })
    }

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

    /// Moves it to `place`: from a camera, its metadata's cameras let go of; from a camera to a quad or back, its image
    /// copied again after (`copy`). Aimed again with `aim`
    ///
    /// # Errors
    ///
    /// When a projector's depth passes the GPU's largest texture
    pub fn set_place(&mut self, gpu: &dyn Gpu, place: NewPlace) -> Result<(), String> {
        match (place, &mut self.place) {
            (NewPlace::Camera(camera), Place::Projector(slot)) => {
                slot.camera = camera;
                slot.klv.clear();
            }
            (NewPlace::Camera(camera), Place::Quad(_)) => self.place = projector_place(gpu, camera)?,
            (NewPlace::Corners(corners), Place::Quad(quad)) => quad.corners = corners,
            (NewPlace::Corners(corners), Place::Projector(_)) => {
                self.place = Place::Quad(QuadPlace {
                    corners,
                    image: QuadImage::new(gpu),
                });
            }
        }

        Ok(())
    }

    /// Its opacity, 0 to 1
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
    }

    /// A drone video's metadata its camera is taken from at each time of the video (`set_time`); none: its own camera
    /// again. Aimed again with `aim`
    pub fn set_klv(&mut self, frames: Vec<KlvFrame>) {
        if let Some(slot) = self.projector_mut() {
            slot.klv = frames;
        }
    }

    /// The packets of its drone video's metadata (`set_klv`); none on a quad or without metadata
    #[must_use]
    pub fn klv(&self) -> &[KlvFrame] {
        self.projector().map_or(&[], |slot| &slot.klv)
    }

    /// The time of a video thrown from a camera (seconds), its camera then taken from its metadata. Aimed again with
    /// `aim`
    pub fn set_time(&mut self, time: f64) {
        if let Some(slot) = self.projector_mut() {
            slot.time = time;
        }
    }

    /// The camera its projector stands and looks from: its own or, for a drone video, its metadata's at its time
    /// (aimed at the relief `ground` gives, longitude and latitude in degrees to metres); None on a quad
    #[must_use]
    pub fn camera(&self, ground: &dyn Fn([f64; 2]) -> Option<f64>) -> Option<ProjectorCamera> {
        let slot = self.projector()?;

        Some(if slot.klv.is_empty() {
            slot.camera.unwrap_or(ProjectorCamera::NOWHERE)
        } else {
            klv::camera_at(&slot.klv, slot.time, Some(ground)).unwrap_or(ProjectorCamera::NOWHERE)
        })
    }

    /// Its projector put where `camera` stands and looks (`camera`'s)
    pub fn aim(&mut self, camera: &ProjectorCamera) {
        if let Some(slot) = self.projector_mut() {
            slot.projector = Projector::from_camera(camera, slot.size);
        }
    }

    /// Copies `source`, `size` texels, as the image it shows: a photo, or a video's current frame (called again at each
    /// new one); whether a projector's image changed size (to `aim` again: its angle of view up follows it)
    ///
    /// # Errors
    ///
    /// As `Picture::copy`
    pub fn copy(&mut self, gpu: &dyn Gpu, source: ImageSource<'_>, size: (u32, u32)) -> Result<bool, String> {
        match &mut self.place {
            Place::Quad(quad) => quad.image.set_image(gpu, source, size).map(|()| false),
            Place::Projector(slot) => {
                slot.image.set_image(gpu, source, size)?;

                let resized = slot.size != Some(size);

                slot.size = Some(size);
                Ok(resized)
            }
        }
    }

    /// Where it stands, to read the ground under it: a quad's middle, a projector's place (longitude, latitude)
    #[must_use]
    pub fn position(&self) -> DVec2 {
        match &self.place {
            Place::Quad(quad) => {
                // Each corner's longitude near the first one's: a quad may lie across the antimeridian
                let first = quad.corners[0].x;

                quad.corners.iter().fold(DVec2::ZERO, |sum, corner| {
                    sum + DVec2::new(longitude_near(corner.x, first), corner.y)
                }) / 4.0
            }
            Place::Projector(p) => p.projector.observer.position,
        }
    }

    /// Whether it throws an image from a camera
    #[must_use]
    pub fn throws(&self) -> bool {
        self.projector().is_some_and(|p| p.image.shown())
    }

    /// Where its projector stands and how far it sees, while it throws an image (the relief round it loaded for it)
    #[must_use]
    pub fn observer(&self) -> Option<&Observer> {
        self.projector()
            .filter(|p| p.image.shown())
            .map(|p| &p.projector.observer)
    }

    /// Its frame from `frame`, `ground` the altitude its own are counted from (metres; the relief's under it, or what a
    /// camera's `AltitudeReference` says): a quad's corners in the view's local frame; a projector's eye, view and
    /// uniforms, with the camera's depth
    pub fn prepare(&mut self, gpu: &dyn Gpu, frame: &ImageryFrame<'_>, ground: f64) {
        let opacity = self.opacity;

        match &mut self.place {
            Place::Quad(quad) => {
                let local = quad
                    .corners
                    .map(|c| frame.view.geodetic(DVec3::new(c.x, c.y, ground + c.z)));

                quad.image.prepare(gpu, local, opacity);
            }
            Place::Projector(slot) => {
                slot.from = None;

                let Some(camera_depth) = frame.camera_depth.filter(|_| slot.image.shown()) else {
                    return;
                };
                let (from, projector_frame) =
                    slot.projector
                        .frame(frame.view, (ground, frame.flat), (frame.canvas, opacity), camera_depth);

                slot.image.prepare(gpu, &projector_frame);
                slot.from = Some(from);
            }
        }
    }

    /// The view its depth of the solid scene is drawn from this frame, while it throws an image
    #[must_use]
    pub fn projector_view(&self) -> Option<&View> {
        self.projector()
            .filter(|p| p.image.shown())
            .and_then(|p| p.from.as_ref())
    }
}

/// A projector's place from `camera`, its image on the GPU
fn projector_place(gpu: &dyn Gpu, camera: Option<ProjectorCamera>) -> Result<Place, String> {
    Ok(Place::Projector(Box::new(ProjectorPlace {
        camera,
        klv: Vec::new(),
        time: 0.0,
        size: None,
        projector: Projector::from_camera(&camera.unwrap_or(ProjectorCamera::NOWHERE), None),
        image: ProjectorImage::new(gpu)?,
        from: None,
    })))
}

/// A set of panoramas: the panorama it shows, if one, and its opacity
pub struct PanoramaSet {
    shown: Option<(Settings, PanoramaImages)>,
    opacity: f32,
}

impl Default for PanoramaSet {
    /// None shown, opaque
    fn default() -> Self {
        Self {
            shown: None,
            opacity: 1.0,
        }
    }
}

impl PanoramaSet {
    /// Shows a panorama, the one it showed before let go of: at `lon`, `lat` (degrees) and `height` (metres above the
    /// ellipsoid), turned by `rotation` (9 numbers, row-major: its frame to east, north, up), its `cameras`, a backdrop
    /// sphere of `radius` metres. Its images come after (`set_image`)
    ///
    /// # Errors
    ///
    /// When `rotation` holds fewer than 9 numbers
    pub fn show(
        &mut self,
        gpu: &dyn Gpu,
        (lon, lat, height): (f64, f64, f64),
        rotation: &[f64],
        cameras: &[CameraCalibration],
        radius: f64,
    ) -> Result<(), String> {
        let settings = Settings::new((lon, lat, height), rotation, cameras, radius, self.opacity)?;

        self.shown = Some((settings, PanoramaImages::new(gpu, cameras.len())));

        Ok(())
    }

    /// Its opacity, 0 to 1
    pub fn set_opacity(&mut self, opacity: f32) {
        let opacity = opacity.clamp(0.0, 1.0);

        self.opacity = opacity;
        if let Some((settings, _)) = &mut self.shown {
            settings.opacity = opacity;
        }
    }

    /// Hides the panorama it shows; whether it showed one
    pub fn clear(&mut self) -> bool {
        self.shown.take().is_some()
    }

    /// Copies the image of camera `index` of the panorama shown (the images sharing the size of the first): whether it
    /// was taken (none shown, or an index past its cameras: not)
    ///
    /// # Errors
    ///
    /// As `PanoramaImages::set_image`
    pub fn set_image(
        &mut self,
        gpu: &dyn Gpu,
        index: usize,
        source: ImageSource<'_>,
        size: (u32, u32),
    ) -> Result<bool, String> {
        match &mut self.shown {
            Some((_, images)) => images.set_image(gpu, index, source, size),
            None => Ok(false),
        }
    }

    /// Whether it shows a panorama with an image
    #[must_use]
    pub fn shows(&self) -> bool {
        self.shown.as_ref().is_some_and(|(_, images)| images.shown())
    }

    /// Its frame from `frame`, with the camera's depth (none: nothing drawn)
    pub fn prepare(&mut self, gpu: &dyn Gpu, frame: &ImageryFrame<'_>) {
        let (Some(camera_depth), Some((settings, images))) = (frame.camera_depth, &mut self.shown) else {
            return;
        };
        let mut cameras = Vec::new();

        images.prepare(
            gpu,
            &settings.frame(&mut cameras, (frame.view, frame.canvas, frame.street), camera_depth),
        );
    }
}

/// Prepares the images in the scene among `layers` (the others left as they are) for the frame seen from `view` on a
/// canvas of `canvas` device pixels, with the camera's depth of the solid scene (none: the panoramas and the projectors
/// not drawn): each image on the relief of `terrain` under it. The depth the projectors draw in turn
/// (`projector_depth`) is made the first time an image is thrown
///
/// # Errors
///
/// The projectors' depth, when the GPU does not make it
pub fn prepare_images<'a, R: Relief>(
    gpu: &dyn Gpu,
    (view, canvas, camera_depth): (&View, (u32, u32), Option<Object>),
    (terrain, nav): (&Option<(R, f32)>, &Navigation),
    layers: impl Iterator<Item = &'a mut (dyn Layer + 'static)>,
    projector_depth: &mut Option<Image>,
) -> Result<(), String> {
    let frame = ImageryFrame {
        view,
        canvas,
        flat: terrain.is_none() && view.globe.factor <= 0.0,
        street: nav.camera.first_person.is_some(),
        camera_depth,
    };
    let relief = relief_ground(terrain);
    let drawn = terrain
        .as_ref()
        .and_then(|(source, exaggeration)| frame_relief(source, *exaggeration));
    let mut throws = false;

    for layer in layers.filter_map(Layer::as_any_mut) {
        if let Some(set) = layer.downcast_mut::<PanoramaSet>() {
            set.prepare(gpu, &frame);
        } else if let Some(image) = layer.downcast_mut::<SceneImage>() {
            let at = image.position();

            let reference = image
                .projector()
                .map_or(AltitudeReference::Ground, |place| place.projector.reference);
            let from = reference.origin(
                || {
                    relief
                        .relief_at(isard_geodesy::crs::mercator(at.x, at.y))
                        .unwrap_or(0.0)
                },
                || sea_level(drawn, at.x, at.y),
            );

            image.prepare(gpu, &frame, from);
            throws |= image.projector_view().is_some();
        }
    }
    if throws && projector_depth.is_none() {
        *projector_depth = Some(gpu.target(TargetFormat::Depth, (SIDE, SIDE))?);
    }

    Ok(())
}

/// What the frame's walk draws of the images in the scene (`frame::SceneImages`): each projector throwing an image,
/// its depth of the solid scene drawn from its view with `depth` (the projectors' shared depth, `TargetFormat::Depth`,
/// `projectors::SIDE` a side), the relief round them `observed_relief` (`Ground::relief_list(true)`); the quads'
/// lists, the panoramas', the projectors'
#[must_use]
pub fn scene_images<'a>(
    images: &[&'a SceneImage],
    panoramas: &[&'a PanoramaSet],
    (depth, observed_relief): (Option<&'a Image>, Option<Listed<'a>>),
) -> SceneImages<'a, View> {
    let thrown = || {
        images.iter().filter_map(|image| match &image.place {
            Place::Projector(p) if p.image.shown() => p.from.as_ref().map(|from| (from, &p.image)),
            _ => None,
        })
    };

    SceneImages {
        depths: depth
            .map(|depth| {
                thrown()
                    .map(|(from, image)| (from, image.depth_target(depth)))
                    .collect()
            })
            .unwrap_or_default(),
        observed_relief,
        quads: images
            .iter()
            .filter_map(|image| match &image.place {
                Place::Quad(quad) if quad.image.shown() => Some(quad.image.listed()),
                _ => None,
            })
            .collect(),
        panoramas: panoramas
            .iter()
            .filter_map(|set| set.shown.as_ref().map(|(_, images)| images))
            .filter(|images| images.shown())
            .map(PanoramaImages::listed)
            .collect(),
        projected: thrown().map(|(_, image)| image.listed()).collect(),
    }
}

/// Drawn by the frame's walk over the frame, on the camera's view alone
impl Layer for SceneImage {
    // Prepared by its host (`ViewHost::prepare_images`)
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// Drawn by the frame's walk over the frame, on the camera's view alone
impl Layer for PanoramaSet {
    // Prepared by its host (`ViewHost::prepare_images`)
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}
