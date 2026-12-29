//! A video file's frames through `AVFoundation`: an `AVAssetReader` decodes the video track in order, each frame a
//! `CMSampleBuffer` with its presentation time, its pixels BGRA in a `CVPixelBuffer`.
//!
//! A reader only goes forward: a time before the frame shown (a loop starting again) or far after it opens a new
//! reader from that time. A track's rotation (a phone's video held upright) is not applied.

use crate::ports::video_decode::{VideoDecode, VideoError, VideoFrame};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaTypeVideo,
    AVURLAsset,
};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeRange, kCMTimePositiveInfinity};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::path::Path;

/// Seconds past the frame shown from which a time is sought with a new reader, instead of decoding every frame up to
/// it (a second of video is 25 to 60 frames, some milliseconds each)
const SEEK_PAST: f64 = 1.0;

/// The time scale the times asked for are given to `AVFoundation` in: ticks a second, finer than any frame rate
const TIME_SCALE: i32 = 60_000;

/// A video file open for decoding
pub struct Video {
    asset: Retained<AVURLAsset>,
    track: Retained<AVAssetTrack>,
    duration: f64,
    /// The reader going forward and its output of decoded frames; none before the first frame is asked for
    reading: Option<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)>,
    /// The frame after the one shown, decoded ahead: shown once the time asked for reaches its own
    next: Option<Retained<CMSampleBuffer>>,
    /// The time the reader was opened from (seconds)
    opened_at: f64,
    /// The time of the frame shown, and its pixels (RGBA8) and size; none since the reader was opened
    shown: Option<f64>,
    rgba: Vec<u8>,
    size: (u32, u32),
}

impl Video {
    /// The video file at `path`, its first video track found
    ///
    /// # Errors
    ///
    /// The file holds no video track `AVFoundation` reads
    pub fn open(path: &Path) -> Result<Self, VideoError> {
        let unreadable = |why: &str| VideoError::Unreadable(format!("{}: {why}", path.display()));
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: a file's URL and no options; the asset reads nothing before its tracks are asked for
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        // SAFETY: the constant of `AVFoundation` naming the video tracks
        let video = unsafe { AVMediaTypeVideo }.ok_or_else(|| unreadable("no AVFoundation"))?;
        // The tracks and the duration are read here, blocking: the file is on the disk
        #[expect(
            deprecated,
            reason = "the asynchronous loading is for assets on the network; this one is a file"
        )]
        // SAFETY: the asset made above
        let tracks = unsafe { asset.tracksWithMediaType(video) };
        let track = tracks.firstObject().ok_or_else(|| unreadable("no video track"))?;
        // SAFETY: as above
        let duration = unsafe { asset.duration().seconds() };

        if !duration.is_finite() || duration <= 0.0 {
            return Err(unreadable("no duration"));
        }

        Ok(Self {
            asset,
            track,
            duration,
            reading: None,
            next: None,
            opened_at: 0.0,
            shown: None,
            rgba: Vec::new(),
            size: (0, 0),
        })
    }

    /// A new reader decoding the track from `time` on, in place of the one going forward
    fn read_from(&mut self, time: f64) -> Result<(), VideoError> {
        let unreadable = |why: String| VideoError::Unreadable(why);

        if let Some((reader, _)) = self.reading.take() {
            // SAFETY: the reader this video made; cancelling a reader that has finished does nothing
            unsafe { reader.cancelReading() };
        }
        self.next = None;
        self.shown = None;
        self.opened_at = time;

        // SAFETY: the asset opened by `open`
        let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(&self.asset) }
            .map_err(|error| unreadable(error.localizedDescription().to_string()))?;
        // SAFETY: Core Video's key for a pixel buffer's format, a CFString: the same object as an NSString
        // (toll-free bridged), and a static
        let format_key = unsafe { &*std::ptr::from_ref(kCVPixelBufferPixelFormatTypeKey).cast::<NSString>() };
        let bgra = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        let settings: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&[format_key], &[&*bgra as &AnyObject]);
        // SAFETY: the asset's own track, and settings asking for decoded BGRA pixels (a format every decoder gives)
        let output = unsafe {
            AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&self.track, Some(&settings))
        };

        // SAFETY: the reader and the output made above, not started yet: the range from `time` to the end, the frames
        // read once here (no copy needed), the output added before the reading starts
        let started = unsafe {
            reader.setTimeRange(CMTimeRange::new(
                CMTime::with_seconds(time, TIME_SCALE),
                kCMTimePositiveInfinity,
            ));
            output.setAlwaysCopiesSampleData(false);
            reader.addOutput(&output);
            reader.startReading()
        };

        if !started {
            // SAFETY: the reader made above
            let why = unsafe { reader.error() }.map(|error| error.localizedDescription().to_string());

            return Err(unreadable(
                why.unwrap_or_else(|| "the reading did not start".to_owned()),
            ));
        }
        self.reading = Some((reader, output));

        Ok(())
    }

    /// The next frame in the reader's order and its time, decoded if it was not yet; None at the end of the video
    fn next_frame(&mut self) -> Result<Option<f64>, VideoError> {
        let Some((reader, output)) = &self.reading else {
            return Ok(None);
        };

        if self.next.is_none() {
            // SAFETY: the output of a reader that has started
            self.next = unsafe { AVAssetReaderOutput::copyNextSampleBuffer(output) };
        }
        // SAFETY: the reader this video made
        if self.next.is_none() && unsafe { reader.status() } == AVAssetReaderStatus::Failed {
            // SAFETY: as above
            let why = unsafe { reader.error() }.map(|error| error.localizedDescription().to_string());

            return Err(VideoError::Unreadable(
                why.unwrap_or_else(|| "the reading failed".to_owned()),
            ));
        }

        // SAFETY: a sample buffer the output gave
        Ok(self
            .next
            .as_ref()
            .map(|sample| unsafe { sample.presentation_time_stamp().seconds() }))
    }

    /// The pixels of `sample` copied into `rgba`, BGRA to RGBA, row by row (a row may be padded)
    fn copy_pixels(&mut self, sample: &CMSampleBuffer) -> Result<(), VideoError> {
        // SAFETY: a sample buffer the output gave; a decoded video frame holds an image buffer
        let pixels: objc2_core_foundation::CFRetained<CVPixelBuffer> = unsafe { sample.image_buffer() }
            .ok_or_else(|| VideoError::Unreadable("a frame without pixels".to_owned()))?;

        // SAFETY: the buffer is held by `pixels` and unlocked below, on every path
        if unsafe { CVPixelBufferLockBaseAddress(&pixels, CVPixelBufferLockFlags::ReadOnly) } != 0 {
            return Err(VideoError::Unreadable("a frame's pixels could not be read".to_owned()));
        }

        let (width, height) = (CVPixelBufferGetWidth(&pixels), CVPixelBufferGetHeight(&pixels));
        let stride = CVPixelBufferGetBytesPerRow(&pixels);
        let base = CVPixelBufferGetBaseAddress(&pixels).cast::<u8>().cast_const();

        let readable = !base.is_null() && stride >= width * 4;

        if readable {
            self.rgba.resize(width * height * 4, 255);
            // SAFETY: a locked BGRA buffer holds `height` rows of `stride` bytes from its base address
            let bgra = unsafe { std::slice::from_raw_parts(base, stride * height) };

            for (from, to) in bgra.chunks_exact(stride).zip(self.rgba.chunks_exact_mut(width * 4)) {
                for (from, to) in from.as_chunks::<4>().0.iter().zip(to.as_chunks_mut::<4>().0) {
                    *to = [from[2], from[1], from[0], 255];
                }
            }
        }
        self.size = (width as u32, height as u32);
        // SAFETY: the buffer locked above, with the same flags
        unsafe { CVPixelBufferUnlockBaseAddress(&pixels, CVPixelBufferLockFlags::ReadOnly) };

        if readable {
            Ok(())
        } else {
            Err(VideoError::Unreadable("a frame's pixels could not be read".to_owned()))
        }
    }
}

impl VideoDecode for Video {
    fn duration(&self) -> f64 {
        self.duration
    }

    fn frame_at(&mut self, time: f64) -> Result<Option<VideoFrame<'_>>, VideoError> {
        let time = time.clamp(0.0, self.duration);
        // A reader opened past the last frame (a sound longer than the picture) shows none: sought from its own time
        let at = self.shown.unwrap_or(self.opened_at);
        let sought = time < at || time > at + SEEK_PAST;

        if self.reading.is_none() || sought {
            self.read_from(time)?;
        }

        // The frames up to `time` passed, the last one kept; the first after a seek shown whatever its time (the
        // reader starts at the frame at or after the time asked for)
        let mut due = None;

        while let Some(at) = self.next_frame()? {
            if self.shown.is_some() && at > time {
                break;
            }
            due = self.next.take();
            self.shown = Some(at);
        }

        let (Some(sample), Some(time)) = (due, self.shown) else {
            return Ok(None);
        };

        self.copy_pixels(&sample)?;

        Ok(Some(VideoFrame {
            time,
            size: self.size,
            rgba: &self.rgba,
        }))
    }
}
