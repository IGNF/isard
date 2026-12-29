//! The images in the scene: photos thrown from their camera or laid on a quad, 360° panoramas, videos
//! (`isard_layers::imagery::layer`), added from their options and prepared for each frame

use super::NativeMap;
use crate::app::backend::NativeBackend;
use crate::app::imagery::{IDENTITY, PlayedVideo, ProjectedImageOptions, ShownPanorama};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_graphic_engine::renderer::frame::SceneImages;
use isard_layers::imagery::klv;
use isard_layers::imagery::layer::{NewPlace, PanoramaSet, SceneImage, prepare_images, scene_images};
use isard_layers::layered_map::frame::ViewHost;
use isard_layers::xyz::native::Image;
use isard_map::camera::View;
use isard_map::map::layer::Layer;
use isard_rhi::memory::ImageSource;

/// How long a panorama waits for the relief under it to refine at most, ms (the page's `RELIEF_WAIT_MS`)
const RELIEF_WAIT_MS: f64 = 5000.0;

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

    /// Shows the panorama asked for once the relief under it is known, then places it again when the map has loaded what
    /// it shows (`RELIEF_WAIT_MS` at most), as the page does: the relief first known is a far tile's, coarse
    pub(super) fn show_panorama(&mut self) -> Result<(), String> {
        let map = &self.map_view.layered.map;
        let Some(mut shown) = self.panorama.take() else {
            return Ok(());
        };
        let Some(height) = shown.ground(map.elevation_at(shown.lon_lat[0], shown.lon_lat[1])) else {
            self.panorama = Some(shown);

            return Ok(());
        };

        match shown.placed {
            None => {
                self.panoramas.push(PanoramaSet::default());

                let index = self.panoramas.len() - 1;

                self.place_panorama(index, &shown, height)?;
                shown.placed = Some((index, height, self.now));
                self.panorama = Some(shown);
            }
            Some((_, _, since)) if (map.tiles_loading || self.still_loads()) && self.now - since < RELIEF_WAIT_MS => {
                self.panorama = Some(shown);
                // Placed again then at the latest, though the map comes to rest before
                self.wake_at(since + RELIEF_WAIT_MS);
            }
            Some((index, placed, _)) if (placed - height).abs() > f64::EPSILON => {
                self.place_panorama(index, &shown, height)?;
            }
            Some(_) => {}
        }

        Ok(())
    }

    /// Shows a panorama in the set `index`, `height` metres above the ellipsoid
    fn place_panorama(&mut self, index: usize, shown: &ShownPanorama, height: f64) -> Result<(), String> {
        let gpu = self.backend.memory();
        let set = &mut self.panoramas[index];
        let [lon, lat] = shown.lon_lat;

        set.set_opacity(shown.opacity);
        set.show(
            gpu,
            (lon, lat, height),
            &IDENTITY,
            std::slice::from_ref(&shown.camera),
            shown.radius,
        )?;
        set.set_image(
            gpu,
            0,
            ImageSource::Rgba(shown.image.pixels()),
            shown.image.dimensions(),
        )?;

        Ok(())
    }

    /// Copies the videos' frames at the frame's time to their images, each thrown from the camera its metadata gives
    /// then, aimed on the relief loaded by now. A video whose frame cannot be copied is told and stops there
    pub(super) fn play_videos(&mut self) {
        let gpu = self.backend.memory();
        let map = &self.map_view.layered.map;
        let ground = |[lon, lat]: [f64; 2]| map.altitude_above_sea(lon, lat);

        for (index, video) in &mut self.videos {
            let image = &mut self.scene_images[*index];

            let copied = video.frame_at(self.now - self.opened).map_or(Ok(false), |frame| {
                image.copy(gpu, ImageSource::Rgba(frame.rgba), frame.size)
            });

            if let Err(error) = copied {
                video.fail(&error);
            }
            image.set_time(video.time());
            if let Some(camera) = image.camera(&ground) {
                image.aim(&camera);
            }
        }
    }

    /// Prepares the images for a frame from `view` on a canvas of `canvas` device pixels, each on the relief under it,
    /// and the depth the projectors see the scene with once one throws an image
    pub(super) fn prepare_scene_images(&mut self, view: &View, canvas: (u32, u32)) -> Result<(), String> {
        let map = &self.map_view.layered.map;
        let panoramas = self.panoramas.iter_mut().map(|set| set as &mut dyn Layer);
        let images = self.scene_images.iter_mut().map(|image| image as &mut dyn Layer);

        prepare_images(
            self.backend.memory(),
            (view, canvas, self.map_view.targets.camera_depth()),
            (&map.terrain, &map.nav),
            panoramas.chain(images),
            &mut self.projector_depth,
        )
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
