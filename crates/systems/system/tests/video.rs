//! `VideoDecode` on Apple's decoder, on a video of 1 s whose sound lasts 4 s (`data/longer-sound.mp4`, made by
//! `ffmpeg -f lavfi -i testsrc=d=1:s=64x64:r=5 -f lavfi -i anullsrc=d=4:r=8000:cl=mono`)

#![cfg(all(feature = "native", target_os = "macos"))]

use isard_system::native::video::open;
use isard_system::ports::video_decode::VideoDecode;
use std::path::Path;

#[test]
fn a_video_shows_again_after_a_time_past_its_last_picture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/longer-sound.mp4");
    let mut video = open(&path).expect("a video");
    let mut shown = |time| video.frame_at(time).expect("read").map(|frame| frame.time);

    assert_eq!(shown(0.0), Some(0.0));
    assert_eq!(shown(3.5), None);
    // The loop back to the start
    assert_eq!(shown(0.0), Some(0.0));
}
