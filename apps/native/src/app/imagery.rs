//! The images in the scene the options ask for, given as the page gives them: `--projected-image` takes
//! `map.addProjectedImage`'s options as JSON (`{"image": …, "camera": {…}, "opacity": …}`), `--panoramas`
//! `map.addPanoramas`'s 360° photos (`{"photos": [{"url": …, "lonLat": […], "heading": …}], "backgroundDistance": …}`),
//! the first shown. Their images are read at the start (a URL, or a file's path), decoded here; then the engine's calls
//! on wgpu, `isard_engine::imagery` on Metal, as the page's.

use isard_layers::imagery::panoramax::PanoramaPhoto;
use isard_layers::imagery::projector::ProjectorCamera;
use isard_layers::imagery::read::CameraCalibration;
use isard_system::native::Network;
use isard_system::native::images::Image;
use serde::Deserialize;

/// The panorama's frame turned to east, north, up: a 360° photo's camera turned to its heading instead
pub const IDENTITY: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// A photo's camera above the ground where it was taken, metres, when it does not say (`PanoramaPhoto::height`)
const PHOTO_HEIGHT: f64 = 2.5;

/// The radius of the sphere a panorama's images are a backdrop on, metres, when the options do not say
const BACKGROUND_DISTANCE: f64 = 1000.0;

/// What `map.addProjectedImage` takes, its image a URL or a file's path
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectedImageOptions {
    /// The photo
    pub image: String,
    /// The camera that took it
    pub camera: ProjectorCamera,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
}

/// What `map.addPanoramas` takes, its 360° photos' form
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanoramaOptions {
    /// The photos, in the order of their walk
    pub photos: Vec<PanoramaPhoto>,
    /// Radius of the sphere around the panorama its images are a backdrop on, metres (default 1000)
    pub background_distance: Option<f64>,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
}

/// A panorama shown at the start: its first photo, where it stands (longitude, latitude, metres above the ground), its
/// camera, its image
pub struct ShownPanorama {
    pub lon_lat: [f64; 2],
    pub height: f64,
    pub camera: CameraCalibration,
    pub radius: f64,
    pub opacity: f32,
    pub image: Image,
}

impl ShownPanorama {
    /// Its camera's height above the ellipsoid on the relief's altitude `ground` under it, once the relief there is
    /// loaded (as the page waits for the map to be idle)
    #[must_use]
    pub fn ground(&self, ground: Option<f64>) -> Option<f64> {
        ground.map(|ground| ground + self.height)
    }
}

/// `--projected-image`'s options read, and its photo
///
/// # Errors
///
/// When the JSON is not the options, or the photo cannot be read
pub fn projected_image(json: &str, network: &Network) -> Result<(ProjectedImageOptions, Image), String> {
    let options: ProjectedImageOptions = serde_json::from_str(json).map_err(|e| format!("--projected-image: {e}"))?;
    let image = read_image(&options.image, network)?;

    Ok((options, image))
}

/// `--panoramas`' options read, and its first photo's panorama
///
/// # Errors
///
/// When the JSON is not the options, holds no photo, or its photo cannot be read
pub fn panorama(json: &str, network: &Network) -> Result<ShownPanorama, String> {
    let options: PanoramaOptions = serde_json::from_str(json).map_err(|e| format!("--panoramas: {e}"))?;
    let photo = options.photos.first().ok_or("--panoramas: no photo")?;

    Ok(ShownPanorama {
        lon_lat: photo.lon_lat,
        height: photo.height.unwrap_or(PHOTO_HEIGHT),
        camera: CameraCalibration::photo(photo.heading.unwrap_or(0.0)),
        radius: options.background_distance.unwrap_or(BACKGROUND_DISTANCE),
        opacity: options.opacity.unwrap_or(1.0),
        image: read_image(&photo.url, network)?,
    })
}

/// An image read from a URL or a file's path, decoded into RGBA pixels
fn read_image(at: &str, network: &Network) -> Result<Image, String> {
    let bytes = if at.contains("://") {
        network
            .get_blocking(&isard_system::Request::new(at))
            .map_err(|e| format!("{at}: {e:?}"))?
            .ok_or_else(|| format!("{at}: not found"))?
    } else {
        std::fs::read(at).map_err(|e| format!("{at}: {e}"))?
    };
    let rgba = image::load_from_memory(&bytes)
        .map_err(|e| format!("{at}: {e}"))?
        .into_rgba8();
    let (width, height) = rgba.dimensions();

    Image::new(width, height, rgba.into_raw()).ok_or_else(|| format!("{at}: an empty image"))
}
