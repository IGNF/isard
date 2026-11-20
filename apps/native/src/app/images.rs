//! The raster tiles' images decoded off the frame's thread, as a browser's `createImageBitmap` does: a pool of threads
//! decoding JPEG and PNG (`image`) to straight RGBA8, resized to the size the engine asks for, through the native
//! host's `Decoder` port. Each image decoded wakes the event loop.

use super::network::Wake;
use image::imageops::FilterType;
use isard_wgpu::host::native::{Decoder, Image, LocalFuture};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::task::Poll;

/// Decoded pixels on their way: width, height, RGBA8
type Pixels = Option<(u32, u32, Vec<u8>)>;

/// An image to decode, and where its pixels go
struct Job {
    bytes: Vec<u8>,
    size: Option<u32>,
    slot: Arc<Mutex<Option<Pixels>>>,
}

/// The decoder: its threads
pub struct Images {
    jobs: Sender<Job>,
}

impl Images {
    /// `threads` decoding, `wake` called once each image is decoded
    pub fn new(threads: usize, wake: &Wake) -> Self {
        let (jobs, queue) = channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));

        for n in 0..threads.max(1) {
            let (wake, queue) = (wake.clone(), queue.clone());

            std::thread::Builder::new()
                .name(format!("isard images {n}"))
                .spawn(move || decode_loop(&wake, &queue))
                .expect("a thread for the images");
        }

        Self { jobs }
    }
}

fn decode_loop(wake: &Wake, queue: &Mutex<Receiver<Job>>) {
    loop {
        let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) else {
            return;
        };
        // The engine let the tile go: its future, which holds the other end, is gone
        if Arc::strong_count(&job.slot) == 1 {
            continue;
        }

        let pixels = decode(&job.bytes, job.size);

        if let Ok(mut slot) = job.slot.lock() {
            *slot = Some(pixels);
        }
        wake();
    }
}

/// An image's bytes as RGBA8 pixels, straight alpha: `size` × `size` (resized), or at its own size without
fn decode(bytes: &[u8], size: Option<u32>) -> Pixels {
    let mut rgba = image::load_from_memory(bytes).ok()?.into_rgba8();

    if let Some(size) = size
        && rgba.dimensions() != (size, size)
    {
        rgba = image::imageops::resize(&rgba, size, size, FilterType::Triangle);
    }

    let (width, height) = rgba.dimensions();

    Some((width, height, rgba.into_raw()))
}

impl Decoder for Images {
    fn decode(&self, bytes: Vec<u8>, size: Option<u32>) -> LocalFuture<Option<Image>> {
        let slot = Arc::new(Mutex::new(None));

        if self
            .jobs
            .send(Job {
                bytes,
                size,
                slot: slot.clone(),
            })
            .is_err()
        {
            return Box::pin(std::future::ready(None));
        }

        Box::pin(std::future::poll_fn(move |_| {
            match slot.lock().ok().and_then(|mut s| s.take()) {
                Some(pixels) => Poll::Ready(pixels.and_then(|(w, h, p)| Image::new(w, h, p))),
                None => Poll::Pending,
            }
        }))
    }
}
