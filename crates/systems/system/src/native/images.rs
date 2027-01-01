//! `ImageDecode` on native threads, as a browser's `createImageBitmap` decodes off the page's main thread: a few
//! threads decoding JPEG, PNG and WebP (the `image` crate) to straight RGBA8, resized to the size asked for, their
//! edges read there when asked. Each image decoded calls the application's wake, so that its event loop runs the task
//! waiting for it.
//!
//! An image is aborted by dropping its future, as natively nothing else cancels a decoding: a thread skips the job
//! of a future gone. A decoder that panics on an image answers an error for it, its thread going on.

use super::caught;
use super::threads::Wake;
use crate::ports::image_decode::{DecodeError, DecodeSize, Decoded, ImageDecode, edges};
use image::imageops::FilterType;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Waker};

/// A decoded image: RGBA8, straight alpha, rows from the top
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Rc<[u8]>,
}

impl Image {
    /// An image of `width` × `height` pixels; None unless `pixels` holds 4 bytes each
    #[must_use]
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == width as usize * height as usize * 4).then(|| Self {
            width,
            height,
            pixels: pixels.into(),
        })
    }

    /// Its pixels: RGBA8, rows from the top
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Its width and height
    #[must_use]
    pub const fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// What a thread decoded: width, height, RGBA8 pixels and the edges asked for, or why it could not
type Pixels = Result<(u32, u32, Vec<u8>, Option<Vec<u8>>), String>;

/// Where a thread puts what it decoded, and the waker of the future waiting for it
#[derive(Default)]
struct Slot {
    pixels: Option<Pixels>,
    waker: Option<Waker>,
}

/// An image to decode, and where its pixels go
struct Job {
    bytes: Vec<u8>,
    size: DecodeSize,
    slot: Arc<Mutex<Slot>>,
}

/// The decoding threads
#[derive(Clone)]
pub struct Images {
    jobs: Sender<Job>,
}

impl Images {
    /// `threads` decoding (one at least), `wake` called once each image is decoded
    ///
    /// # Errors
    ///
    /// A thread could not be made
    pub fn new(threads: usize, wake: &Wake) -> std::io::Result<Self> {
        let (jobs, queue) = channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));

        for n in 0..threads.max(1) {
            let (wake, queue) = (wake.clone(), queue.clone());

            std::thread::Builder::new()
                .name(format!("isard images {n}"))
                .spawn(move || decode_loop(&wake, &queue))?;
        }

        Ok(Self { jobs })
    }
}

thread_local! {
    /// The calling thread's decoding threads (`set_images`)
    static IMAGES: RefCell<Option<Images>> = const { RefCell::new(None) };
}

/// The threads decoding the images the calling thread asks for, made with the application's wake (`Images::new`): each
/// image decoded wakes its event loop. Without, `decoding_threads` gives none and no image is decoded
pub fn set_images(images: Images) {
    IMAGES.with(|i| *i.borrow_mut() = Some(images));
}

/// The calling thread's decoding threads (`set_images`)
#[must_use]
pub fn decoding_threads() -> Option<Images> {
    IMAGES.with(|i| i.borrow().clone())
}

/// A thread's loop: the next image, unless its caller let it go, until the `Images` are dropped
fn decode_loop(wake: &Wake, queue: &Mutex<Receiver<Job>>) {
    loop {
        let Ok(job) = queue.lock().unwrap_or_else(PoisonError::into_inner).recv() else {
            return;
        };
        // The caller let the image go: its future, which holds the other end, is gone
        if Arc::strong_count(&job.slot) == 1 {
            continue;
        }

        let pixels = caught(|| decode(&job.bytes, job.size));
        let waker = {
            let mut slot = job.slot.lock().unwrap_or_else(PoisonError::into_inner);

            slot.pixels = Some(pixels);
            slot.waker.take()
        };

        if let Some(waker) = waker {
            waker.wake();
        }
        wake();
    }
}

/// An image's bytes as RGBA8 pixels, straight alpha, at `size` (a square resized, or its own size); its edges read
/// when asked. The orientation its EXIF gives is not applied, as the browser's is
fn decode(bytes: &[u8], size: DecodeSize) -> Pixels {
    let mut rgba = image::load_from_memory(bytes).map_err(|e| e.to_string())?.into_rgba8();

    if let Some((width, height)) = size.dimensions()
        && rgba.dimensions() != (width, height)
    {
        let filter = if matches!(size, DecodeSize::Pixels(_)) {
            FilterType::Nearest
        } else {
            FilterType::Triangle
        };

        rgba = image::imageops::resize(&rgba, width, height, filter);
    }

    let (width, height) = rgba.dimensions();
    let edges = match size {
        DecodeSize::SquareWithEdges(square) => Some(edges(rgba.as_raw(), square as usize)),
        DecodeSize::Own | DecodeSize::Square(_) | DecodeSize::Pixels(_) | DecodeSize::Sized(..) => None,
    };

    Ok((width, height, rgba.into_raw(), edges))
}

impl ImageDecode for Images {
    type Encoded = Vec<u8>;
    type Image = Image;

    /// Decoded on a thread; aborted by dropping the future (never `DecodeError::Aborted` here)
    async fn decode(&self, bytes: Vec<u8>, size: DecodeSize) -> Result<Decoded<Image>, DecodeError> {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let job = Job {
            bytes,
            size,
            slot: slot.clone(),
        };

        self.jobs
            .send(job)
            .map_err(|_| DecodeError::Unreadable("no decoding thread left".into()))?;

        let pixels = std::future::poll_fn(|context| {
            let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);

            if let Some(pixels) = slot.pixels.take() {
                return Poll::Ready(pixels);
            }
            slot.waker = Some(context.waker().clone());

            Poll::Pending
        })
        .await
        .map_err(DecodeError::Unreadable)?;
        let (width, height, rgba, edges) = pixels;
        let image = Image::new(width, height, rgba).ok_or_else(|| DecodeError::Unreadable("a short image".into()))?;

        Ok(Decoded { image, edges })
    }

    async fn decode_pixels(&self, bytes: Vec<u8>, side: u32) -> Result<Vec<u8>, DecodeError> {
        let decoded = self.decode(bytes, DecodeSize::Pixels(side)).await?;

        Ok(decoded.image.pixels().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::block_on;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A PNG of `side` × `side` pixels, red its column and green its row
    fn png(side: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(side, side, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());

        image.write_to(&mut bytes, image::ImageFormat::Png).expect("a PNG");
        bytes.into_inner()
    }

    fn images() -> Images {
        Images::new(1, &(Arc::new(|| {}) as Wake)).expect("a decoding thread")
    }

    /// A wake counting its calls
    fn counted() -> (Wake, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();

        (Arc::new(move || _ = counter.fetch_add(1, Ordering::SeqCst)), calls)
    }

    /// A waker counting its wakes
    struct Woken(AtomicUsize);

    impl std::task::Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// `jobs` decoded by `decode_loop` on this thread, to its end (the queue closed): the wake's calls
    fn decoded(jobs: Vec<Job>) -> usize {
        let (wake, calls) = counted();
        let (sender, queue) = channel();

        for job in jobs {
            sender.send(job).expect("queued");
        }
        drop(sender);
        decode_loop(&wake, &Mutex::new(queue));

        calls.load(Ordering::SeqCst)
    }

    fn job(bytes: Vec<u8>, slot: &Arc<Mutex<Slot>>) -> Job {
        Job {
            bytes,
            size: DecodeSize::Square(4),
            slot: slot.clone(),
        }
    }

    #[test]
    fn an_image_is_decoded_at_its_own_size_without_one() {
        let decoded = block_on(images().decode(png(3), DecodeSize::Own)).expect("decoded");

        assert_eq!(decoded.image.dimensions(), (3, 3));
        assert_eq!(&decoded.image.pixels()[4..8], &[1, 0, 0, 255]);
        assert_eq!(decoded.edges, None);
    }

    #[test]
    fn an_image_is_resized_to_the_size_asked_its_edges_read_when_asked() {
        let images = images();
        let decoded = block_on(images.decode(png(8), DecodeSize::SquareWithEdges(4))).expect("decoded");

        assert_eq!(decoded.image.dimensions(), (4, 4));
        assert_eq!(decoded.edges.map(|edges| edges.len()), Some(4 * 16));

        let unread = block_on(images.decode(png(4), DecodeSize::Square(4))).expect("decoded");

        assert_eq!(unread.edges, None);
    }

    #[test]
    fn bytes_that_are_no_image_are_unreadable() {
        let failed = block_on(images().decode(b"not an image".to_vec(), DecodeSize::Square(4)));

        assert!(matches!(failed, Err(DecodeError::Unreadable(_))));
    }

    #[test]
    fn the_job_of_a_dropped_future_is_skipped() {
        // The future's end of the slot dropped: only the job holds it
        let gone = job(png(4), &Arc::new(Mutex::new(Slot::default())));

        assert_eq!(decoded(vec![gone]), 0);
    }

    #[test]
    fn the_wake_is_called_once_per_image_decoded() {
        let slots: Vec<_> = (0..2).map(|_| Arc::new(Mutex::new(Slot::default()))).collect();

        assert_eq!(decoded(slots.iter().map(|slot| job(png(4), slot)).collect()), 2);
        assert!(
            slots
                .iter()
                .all(|slot| matches!(slot.lock().unwrap().pixels, Some(Ok(_))))
        );
    }

    #[test]
    fn a_decoding_failure_wakes_its_caller_with_an_error() {
        let woken = Arc::new(Woken(AtomicUsize::new(0)));
        let slot = Arc::new(Mutex::new(Slot {
            pixels: None,
            waker: Some(Waker::from(woken.clone())),
        }));

        assert_eq!(decoded(vec![job(b"not an image".to_vec(), &slot)]), 1);
        assert_eq!(woken.0.load(Ordering::SeqCst), 1);
        assert!(matches!(slot.lock().unwrap().pixels, Some(Err(_))));
    }

    #[test]
    fn every_format_of_the_port_is_decoded() {
        for format in [
            image::ImageFormat::Png,
            image::ImageFormat::Jpeg,
            image::ImageFormat::WebP,
        ] {
            let grey = image::RgbImage::from_pixel(16, 16, image::Rgb([128, 128, 128]));
            let mut bytes = std::io::Cursor::new(Vec::new());

            grey.write_to(&mut bytes, format).expect("an image");

            let decoded = block_on(images().decode(bytes.into_inner(), DecodeSize::Own)).expect("decoded");

            assert_eq!(decoded.image.dimensions(), (16, 16), "{format:?}");
            // JPEG rounds a colour by a level or two
            assert!(
                decoded.image.pixels()[..3].iter().all(|v| v.abs_diff(128) <= 2),
                "{format:?}"
            );
        }
    }
}
