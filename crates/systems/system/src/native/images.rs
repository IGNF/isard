//! `ImageDecode` on native threads, as a browser's `createImageBitmap` decodes off the page's main thread: a few threads
//! decoding JPEG and PNG (the `image` crate) to straight RGBA8, resized to the size asked for, their edges read there
//! when asked. Each image decoded calls the application's wake, so that its event loop runs the task waiting for it.

use super::threads::Wake;
use crate::ports::image_decode::{DecodeError, Decoded, ImageDecode, edges};
use image::imageops::FilterType;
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
    size: Option<u32>,
    edges: bool,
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

        let pixels = decode(&job.bytes, job.size, job.edges);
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

/// An image's bytes as RGBA8 pixels, straight alpha: `size` × `size` (resized), or at its own size without; its edges
/// read when `with_edges` and decoded at a size
fn decode(bytes: &[u8], size: Option<u32>, with_edges: bool) -> Pixels {
    let mut rgba = image::load_from_memory(bytes).map_err(|e| e.to_string())?.into_rgba8();

    if let Some(size) = size
        && rgba.dimensions() != (size, size)
    {
        rgba = image::imageops::resize(&rgba, size, size, FilterType::Triangle);
    }

    let (width, height) = rgba.dimensions();
    let edges = size
        .filter(|_| with_edges)
        .map(|size| edges(rgba.as_raw(), size as usize));

    Ok((width, height, rgba.into_raw(), edges))
}

impl ImageDecode for Images {
    type Encoded = Vec<u8>;
    type Image = Image;

    async fn decode(&self, bytes: Vec<u8>, size: Option<u32>, edges: bool) -> Result<Decoded<Image>, DecodeError> {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let job = Job {
            bytes,
            size,
            edges,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::block_on;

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

    #[test]
    fn an_image_is_decoded_at_its_own_size_without_one() {
        let decoded = block_on(images().decode(png(3), None, true)).expect("decoded");

        assert_eq!(decoded.image.dimensions(), (3, 3));
        assert_eq!(&decoded.image.pixels()[4..8], &[1, 0, 0, 255]);
        assert_eq!(decoded.edges, None);
    }

    #[test]
    fn an_image_is_resized_to_the_size_asked_its_edges_read_when_asked() {
        let images = images();
        let decoded = block_on(images.decode(png(8), Some(4), true)).expect("decoded");

        assert_eq!(decoded.image.dimensions(), (4, 4));
        assert_eq!(decoded.edges.map(|edges| edges.len()), Some(4 * 16));

        let unread = block_on(images.decode(png(4), Some(4), false)).expect("decoded");

        assert_eq!(unread.edges, None);
    }

    #[test]
    fn bytes_that_are_no_image_are_unreadable() {
        let failed = block_on(images().decode(b"not an image".to_vec(), Some(4), false));

        assert!(matches!(failed, Err(DecodeError::Unreadable(_))));
    }
}
