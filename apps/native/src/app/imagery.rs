//! The images in the scene the options ask for, given as the page gives them: `--projected-image` takes
//! `map.addProjectedImage`'s options as JSON (`{"image": …, "camera": {…}, "opacity": …}`), `--panoramas`
//! `map.addPanoramas`'s 360° photos (`{"photos": [{"url": …, "lonLat": […], "heading": …}], "backgroundDistance": …}`),
//! the first shown, `--video` `map.addVideo`'s (`{"video": …, "klv": …}` or with a `camera` or `corners`). Their images
//! are read at the start (a URL, or a file's path), decoded here, on a thread (`opening`); then added to the map
//! (`isard_layers::imagery::layer`) as the page's.
//!
//! A video plays on the map's clock (as Cesium's `VideoSynchronizer`: the map's time decides the frame shown, the
//! video looping), where the page's `<video>` element has its own: `PlayedVideo::frame_at` takes the frame's time.

use super::open::DiskOrNetwork;
use super::{file_path, file_url};
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder as _, ImageReader, RgbaImage};
use isard_layers::imagery::panoramax::PanoramaPhoto;
use isard_layers::imagery::projector::ProjectorCamera;
use isard_layers::imagery::read::CameraCalibration;
use isard_system::native::video::Video;
use isard_system::{VideoDecode, VideoFrame};
use serde::Deserialize;
use std::io::{Cursor, ErrorKind, Write as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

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

/// What `map.addVideo` takes, its video and its metadata each a URL or a file's path
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoOptions {
    /// The video's file
    pub video: String,
    /// The camera it is thrown from
    pub camera: Option<ProjectorCamera>,
    /// The quad it is laid on (`QuadCorners`)
    pub corners: Option<Vec<Vec<f64>>>,
    /// Its metadata (MISB ST 0601): the video's own MPEG-TS file or a stream of KLV packets
    pub klv: Option<String>,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
}

/// A video playing in the scene: its options, its metadata's bytes as read (KLV), its decoder
pub struct PlayedVideo {
    pub options: VideoOptions,
    pub klv: Vec<u8>,
    frames: Video,
    /// The copy its decoder reads, for a video given by its URL; after `frames`, to be deleted once they are let go
    _downloaded: Option<TemporaryFile>,
    /// Stays on its first frame: a screenshot, the same whenever it is taken
    still: bool,
    /// The time of the frame shown, seconds of the video
    time: f64,
    /// Its decoding failed (said once): the frame shown stays
    failed: bool,
}

impl PlayedVideo {
    /// It cannot go on: told, the frame shown stays
    pub fn fail(&mut self, error: &str) {
        eprintln!("isard-native: {}: {error}", self.options.video);
        self.failed = true;
    }

    /// The frame to show at the map's clock `now` (ms since the map opened), the video looping; None while the frame
    /// shown is still the one
    pub fn frame_at(&mut self, now: f64) -> Option<VideoFrame<'_>> {
        if self.failed {
            return None;
        }

        let time = if self.still {
            0.0
        } else {
            (now / 1000.0) % self.frames.duration()
        };
        let frame = match self.frames.frame_at(time) {
            Ok(frame) => frame,
            Err(error) => {
                eprintln!("isard-native: {}: {error}", self.options.video);
                self.failed = true;

                None
            }
        };

        if let Some(frame) = &frame {
            self.time = frame.time;
        }

        frame
    }

    /// The time of the frame shown (seconds of the video): the time its camera is taken from its metadata at
    #[must_use]
    pub const fn time(&self) -> f64 {
        self.time
    }

    /// Whether it asks for the map's next frame: it plays
    #[must_use]
    pub const fn plays(&self) -> bool {
        !self.still && !self.failed
    }
}

/// A panorama shown at the start: its first photo, where it stands (longitude, latitude, metres above the ground), its
/// camera, its image
pub struct ShownPanorama {
    pub lon_lat: [f64; 2],
    pub height: f64,
    pub camera: CameraCalibration,
    pub radius: f64,
    pub opacity: f32,
    pub image: RgbaImage,
    /// Once shown: its set in the map's `panoramas`, the height it stands at (metres above the ellipsoid), when it was
    /// first shown (ms)
    pub placed: Option<(usize, f64, f64)>,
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
pub fn projected_image(json: &str, files: &DiskOrNetwork) -> Result<(ProjectedImageOptions, RgbaImage), String> {
    let options: ProjectedImageOptions = serde_json::from_str(json).map_err(|e| format!("--projected-image: {e}"))?;
    let image = read_image(&options.image, files)?;

    Ok((options, image))
}

/// `--panoramas`' options read, and its first photo's panorama
///
/// # Errors
///
/// When the JSON is not the options, holds no photo, or its photo cannot be read
pub fn panorama(json: &str, files: &DiskOrNetwork) -> Result<ShownPanorama, String> {
    let options: PanoramaOptions = serde_json::from_str(json).map_err(|e| format!("--panoramas: {e}"))?;
    let photo = options.photos.first().ok_or("--panoramas: no photo")?;

    Ok(ShownPanorama {
        lon_lat: photo.lon_lat,
        height: photo.height.unwrap_or(PHOTO_HEIGHT),
        camera: CameraCalibration::photo(photo.heading.unwrap_or(0.0)),
        radius: options.background_distance.unwrap_or(BACKGROUND_DISTANCE),
        opacity: options.opacity.unwrap_or(1.0),
        image: read_image(&photo.url, files)?,
        placed: None,
    })
}

/// A video read, before the system's decoder opens it: its options, the file it is in, its metadata's packets
pub struct ReadVideo {
    options: VideoOptions,
    path: PathBuf,
    downloaded: Option<TemporaryFile>,
    klv: Vec<u8>,
}

/// `--video`'s options read, its video downloaded unless it is a file, and its metadata's packets
///
/// # Errors
///
/// When the JSON is not the options, the video or its metadata cannot be read
pub fn video(json: &str, files: &DiskOrNetwork) -> Result<ReadVideo, String> {
    let options: VideoOptions = serde_json::from_str(json).map_err(|e| format!("--video: {e}"))?;
    // The operating system's decoder reads a file, not a URL
    let (path, downloaded) = match file_path(&file_url(&options.video)?) {
        Some(path) => (PathBuf::from(path), None),
        None => {
            let bytes = files.read(&options.video)?;
            let file = TemporaryFile::write(&bytes, video_extension(&options.video))?;

            (file.0.clone(), Some(file))
        }
    };
    let klv = match &options.klv {
        Some(at) => files.read(at)?,
        None => Vec::new(),
    };

    Ok(ReadVideo {
        options,
        path,
        downloaded,
        klv,
    })
}

impl ReadVideo {
    /// It, open for decoding; `still`: kept on its first frame (a screenshot)
    ///
    /// # Errors
    ///
    /// When the file is not a video the system reads, or this OS decodes no video yet
    pub fn open(self, still: bool) -> Result<PlayedVideo, String> {
        let Self {
            options,
            path,
            downloaded,
            klv,
        } = self;
        let frames = isard_system::native::video::open(&path).map_err(|e| format!("--video {}: {e}", options.video))?;

        Ok(PlayedVideo {
            options,
            klv,
            frames,
            _downloaded: downloaded,
            still,
            time: 0.0,
            failed: false,
        })
    }
}

/// A file of the system's temporary folder, of this process alone, deleted once it is let go
struct TemporaryFile(PathBuf);

impl TemporaryFile {
    /// A new one holding `bytes`; its extension tells the decoder the format
    fn write(bytes: &[u8], extension: &str) -> Result<Self, String> {
        static WRITTEN: AtomicU32 = AtomicU32::new(0);

        loop {
            let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
            let name = format!("isard-video-{}-{number}.{extension}", std::process::id());
            let path = std::env::temp_dir().join(name);

            // A new file only: a link of this name put there by another user is not followed
            let mut written = match std::fs::File::create_new(&path) {
                Ok(written) => written,
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("{}: {error}", path.display())),
            };
            // Made before the bytes are written: a file written in part is deleted too
            let file = Self(path);

            written
                .write_all(bytes)
                .map_err(|e| format!("{}: {e}", file.0.display()))?;

            return Ok(file);
        }
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.0) {
            eprintln!("isard-native: {} not deleted: {error}", self.0.display());
        }
    }
}

/// The extension of the file at a URL, its query and fragment left out; `mp4` when it has none
fn video_extension(url: &str) -> &str {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or(path);

    name.rsplit_once('.').map_or("mp4", |(_, extension)| extension)
}

/// The most pixels across or down a photo keeps, as the page's (`imagery/scene-images.ts`): the largest texture every
/// GPU has
const PHOTO_SIZE: u32 = 8192;

/// A photo read from a URL or a file's path (`decode_photo`)
fn read_image(at: &str, files: &DiskOrNetwork) -> Result<RgbaImage, String> {
    decode_photo(&files.read(at)?).map_err(|e| format!("{at}: {e}"))
}

/// A photo decoded into RGBA pixels, turned as its camera was held (its EXIF orientation), `PHOTO_SIZE` at most
fn decode_photo(bytes: &[u8]) -> Result<RgbaImage, String> {
    let read = || -> image::ImageResult<DynamicImage> {
        let mut decoder = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()?
            .into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut photo = DynamicImage::from_decoder(decoder)?;

        photo.apply_orientation(orientation);
        Ok(photo)
    };
    let photo = read().map_err(|e| e.to_string())?;
    let photo = if photo.width().max(photo.height()) > PHOTO_SIZE {
        photo.resize(PHOTO_SIZE, PHOTO_SIZE, FilterType::Triangle)
    } else {
        photo
    };

    Ok(photo.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder as _;
    use image::codecs::png::PngEncoder;

    #[test]
    fn a_photo_is_turned_as_its_camera_was_held() {
        // A PNG 3 pixels wide and 2 high, then the same with the EXIF of a phone held upright (orientation 6: the top of
        // the scene is on the right)
        let mut upright = Vec::new();

        image::RgbImage::new(3, 2)
            .write_to(&mut Cursor::new(&mut upright), image::ImageFormat::Png)
            .unwrap();

        let mut turned = Vec::new();
        let mut encoder = PngEncoder::new(&mut turned);
        let exif = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";

        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder
            .write_image(&[0; 18], 3, 2, image::ExtendedColorType::Rgb8)
            .unwrap();

        for (bytes, size) in [(upright, (3, 2)), (turned, (2, 3))] {
            let photo = decode_photo(&bytes).unwrap();

            assert_eq!((photo.width(), photo.height()), size);
        }
    }

    #[test]
    fn a_photo_larger_than_a_texture_is_made_smaller() {
        let mut panorama = Vec::new();

        image::GrayImage::new(10_000, 5)
            .write_to(&mut Cursor::new(&mut panorama), image::ImageFormat::Png)
            .unwrap();

        let photo = decode_photo(&panorama).unwrap();

        assert_eq!((photo.width(), photo.height()), (8192, 4));
    }

    #[test]
    fn a_temporary_file_does_not_write_over_another_s() {
        let first = TemporaryFile::write(b"one", "ts").unwrap();
        let number: u32 = first
            .0
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .rsplit('-')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        // Names the next ones would take, already there
        let taken: Vec<PathBuf> = (1..4)
            .map(|k| std::env::temp_dir().join(format!("isard-video-{}-{}.ts", std::process::id(), number + k)))
            .collect();

        for path in &taken {
            std::fs::write(path, b"another's").unwrap();
        }

        let second = TemporaryFile::write(b"two", "ts").unwrap();
        let kept = taken.iter().all(|path| std::fs::read(path).unwrap() == b"another's");

        for path in &taken {
            std::fs::remove_file(path).unwrap();
        }
        assert!(kept && std::fs::read(&second.0).unwrap() == b"two");
    }

    #[test]
    fn a_temporary_file_lasts_as_long_as_it_is_held() {
        let [first, second] = [b"one", b"two"].map(|bytes| TemporaryFile::write(bytes, "mp4").unwrap());
        let path = first.0.clone();

        assert_ne!(path, second.0);
        assert_eq!(std::fs::read(&path).unwrap(), b"one");
        assert_eq!(path.extension().unwrap(), "mp4");

        drop(first);
        assert!(!path.exists());
        assert_eq!(std::fs::read(&second.0).unwrap(), b"two");
    }

    #[test]
    fn a_video_s_extension_is_its_path_s() {
        assert_eq!(video_extension("https://a.fr/drone/truck.ts?token=a/b.c"), "ts");
        assert_eq!(video_extension("https://a.fr/truck.mp4#t=10.5"), "mp4");
        assert_eq!(video_extension("https://a.fr/v1.2/stream"), "mp4");
    }
}
