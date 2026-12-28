//! What several tests of the crate read the recordings with.

use std::io::Read as _;

/// The repository's root
pub fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// A recording at `file` (from the root, gzipped), its bytes
pub fn gunzipped(file: &str) -> Vec<u8> {
    let raw = std::fs::read(format!("{}/{file}", root())).expect("a recording");
    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .expect("gzipped");

    out
}
