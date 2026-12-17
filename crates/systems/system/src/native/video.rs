//! The `VideoDecode` port natively: a video file's frames decoded by the operating system's own decoder, `AVFoundation`
//! on Apple's systems (`avfoundation`). Elsewhere none yet (`GStreamer` or `FFmpeg` on Linux, Media Foundation on
//! Windows): `open` says so.
//!
//! A frame is decoded on the thread that asks for it (a 1280 × 720 H.264 frame in about a millisecond on Apple's
//! hardware decoder), only when the time asked for reaches the next frame's.

#[cfg(target_vendor = "apple")]
mod avfoundation;

use crate::ports::video_decode::VideoError;
use std::path::Path;

#[cfg(target_vendor = "apple")]
pub use avfoundation::Video;

/// A video open for decoding: none can be on this operating system yet
#[cfg(not(target_vendor = "apple"))]
pub enum Video {}

#[cfg(not(target_vendor = "apple"))]
impl crate::ports::video_decode::VideoDecode for Video {
    fn duration(&self) -> f64 {
        match *self {}
    }

    fn frame_at(&mut self, _: f64) -> Result<Option<crate::ports::video_decode::VideoFrame<'_>>, VideoError> {
        match *self {}
    }
}

/// The video file at `path` open for decoding, nothing decoded yet
///
/// # Errors
///
/// The file is not a video the platform reads, or this operating system has no decoder yet
/// (`VideoError::Unavailable`)
pub fn open(path: &Path) -> Result<Video, VideoError> {
    #[cfg(target_vendor = "apple")]
    return Video::open(path);

    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = path;

        Err(VideoError::Unavailable)
    }
}
