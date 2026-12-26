//! The images in the scene: photos thrown from their camera or laid on a quad, 360° panoramas, videos
//! (`isard_layers::imagery::layer`), added from their options and prepared for each frame

use super::NativeMap;
use crate::app::backend::NativeBackend;
use crate::app::imagery::{IDENTITY, PlayedVideo, ProjectedImageOptions};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_graphic_engine::renderer::frame::SceneImages;
use isard_graphic_engine::renderer::projections::projectors::SIDE as PROJECTOR_SIDE;
use isard_layers::imagery::klv;
use isard_layers::imagery::layer::{ImageryFrame, NewPlace, PanoramaSet, SceneImage, scene_images};
use isard_layers::xyz::native::Image;
use isard_map::camera::View;
use isard_rhi::memory::{ImageSource, TargetFormat};

impl<B: NativeBackend> NativeMap<B> {
    /// Adds a photo thrown onto the scene from the camera that took it
    ///
    /// # Errors
    ///
    /// When the backend makes no texture for it
    pub(in crate::app) fn add_projected_image(
        &mut self,
        projected: &ProjectedImageOptions,
        photo: &Image,
    ) -> Result<(), String> {
        let gpu = self.backend.memory();
        let mut image = SceneImage::new(gpu)?;

        image.set_place(gpu, NewPlace::Camera(Some(projected.camera)))?;
        image.set_opacity(projected.opacity.unwrap_or(1.0));
        image.copy(gpu, ImageSource::Rgba(photo.pixels()), photo.dimensions())?;
        image.aim(&projected.camera);
        self.scene_images.push(image);

        Ok(())
    }

    /// Adds a video, laid on its corners or thrown from its camera, or from those of its metadata
    ///
    /// # Errors
    ///
    /// When the backend makes no texture for it
    pub(in crate::app) fn add_video(&mut self, video: PlayedVideo) -> Result<(), String> {
        let gpu = self.backend.memory();
        let mut image = SceneImage::new(gpu)?;
        let place = match &video.options.corners {
            Some(corners) => NewPlace::quad(corners),
            None => NewPlace::Camera(video.options.camera),
        };

        image.set_place(gpu, place)?;
        image.set_opacity(video.options.opacity.unwrap_or(1.0));
        image.set_klv(klv::parse(&video.klv));
        self.videos.push((self.scene_images.len(), video));
        self.scene_images.push(image);

        Ok(())
    }

    /// Shows the panorama asked for, once the relief under it is known
    pub(super) fn show_panorama(&mut self) -> Result<(), String> {
        let gpu = self.backend.memory();
        let map = &self.map_view.layered.map;
        let known = |lon_lat: [f64; 2]| map.elevation_at(lon_lat[0], lon_lat[1]);
        let Some(shown) = self
            .panorama
            .take_if(|shown| shown.ground(known(shown.lon_lat)).is_some())
        else {
            return Ok(());
        };
        let [lon, lat] = shown.lon_lat;
        let height = shown.ground(known(shown.lon_lat)).unwrap_or(shown.height);
        let mut set = PanoramaSet::default();

        set.set_opacity(shown.opacity);
        set.show(gpu, (lon, lat, height), &IDENTITY, &[shown.camera], shown.radius)?;
        set.set_image(
            gpu,
            0,
            ImageSource::Rgba(shown.image.pixels()),
            shown.image.dimensions(),
        )?;
        self.panoramas.push(set);

        Ok(())
    }

    /// Copies the videos' frames at the frame's time to their images, each thrown from the camera its metadata gives
    /// then, aimed on the relief loaded by now
    pub(super) fn play_videos(&mut self) -> Result<(), String> {
        let gpu = self.backend.memory();
        let map = &self.map_view.layered.map;
        let ground = |[lon, lat]: [f64; 2]| map.elevation_at(lon, lat);

        for (index, video) in &mut self.videos {
            let image = &mut self.scene_images[*index];

            if let Some(frame) = video.frame_at(self.now) {
                image.copy(gpu, ImageSource::Rgba(frame.rgba), frame.size)?;
            }
            image.set_time(video.time());
            if let Some(camera) = image.camera(&ground) {
                image.aim(&camera);
            }
        }

        Ok(())
    }

    /// Prepares the images for a frame from `view` on a canvas of `canvas` device pixels, each on the relief under it,
    /// and the depth the projectors see the scene with once one throws an image
    pub(super) fn prepare_scene_images(&mut self, view: &View, canvas: (u32, u32)) -> Result<(), String> {
        let gpu = self.backend.memory();
        let map = &self.map_view.layered.map;
        let imagery = &ImageryFrame {
            view,
            canvas,
            flat: map.terrain.is_none() && view.globe.factor <= 0.0,
            street: map.nav.camera.first_person.is_some(),
            camera_depth: self.map_view.targets.camera_depth(),
        };

        for set in &mut self.panoramas {
            set.prepare(gpu, imagery);
        }
        for image in &mut self.scene_images {
            let at = image.position();

            image.prepare(gpu, imagery, map.elevation_at(at.x, at.y));
        }
        if self.projector_depth.is_none() && self.scene_images.iter().any(SceneImage::throws) {
            self.projector_depth = Some(gpu.target(TargetFormat::Depth, (PROJECTOR_SIDE, PROJECTOR_SIDE))?);
        }

        Ok(())
    }

    /// What the frame draws of the images: theirs, the projectors' depth, the relief round them
    /// (`Map::observed_relief`'s)
    pub(super) fn drawn_images<'a>(&'a self, observed_relief: Option<&'a DrawList>) -> SceneImages<'a, View> {
        let ground = &self.map_view.layered.map.ground as &dyn Resources;

        scene_images(
            &self.scene_images.iter().collect::<Vec<_>>(),
            &self.panoramas.iter().collect::<Vec<_>>(),
            (
                self.projector_depth.as_ref(),
                observed_relief.map(|list| (list, ground).into()),
            ),
        )
    }
}
