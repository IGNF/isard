//! The `VideoDecode` port: a video's frames decoded, each given with its time in the video, through `AVFoundation` on
//! Apple's systems (`native::video`), or an application's own decoder.
//!
//! The caller gives the time: the map's clock drives the video (as Cesium's `VideoSynchronizer` does), so a video
//! plays, pauses and loops with the map, and a frame is thrown from the camera its metadata gives at that same time.
//! A browser's `<video>` element has its own clock and gives its frames to the GPU itself: the page does not use this
//! port. Only Apple's decoder is written (`native::video`): the port is where those of other systems go.

use std::fmt;

/// A video open for decoding
pub trait VideoDecode {
    /// The video's length, seconds
    fn duration(&self) -> f64;

    /// The frame shown at `time` (seconds from the video's start): the last one starting at or before it. None when it
    /// is the frame given last (nothing new to show). A time before the frame given last (a loop starting again) or
    /// far after it is sought
    ///
    /// # Errors
    ///
    /// The video cannot be read further
    fn frame_at(&mut self, time: f64) -> Result<Option<VideoFrame<'_>>, VideoError>;
}

/// A decoded frame of a video, held by its decoder until the next one
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoFrame<'a> {
    /// When the frame starts, seconds from the video's start
    pub time: f64,
    /// Width and height, pixels
    pub size: (u32, u32),
    /// RGBA8 pixels, opaque, rows from the top
    pub rgba: &'a [u8],
}

/// Why a video gives no frame
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoError {
    /// No decoder on this operating system yet
    Unavailable,
    /// The file is not a video the platform reads, or its reading stopped, with why
    Unreadable(String),
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("videos are not available on this OS yet"),
            Self::Unreadable(why) => write!(f, "not a video ({why})"),
        }
    }
}

impl std::error::Error for VideoError {}
