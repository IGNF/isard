//! Images and videos in the scene: projectors throwing them onto it (`projectors`), quads laying them in space
//! (`quads`), street-level panoramas (`panorama`), the images the page gives them (`images`)

#[cfg(target_arch = "wasm32")]
pub(super) mod images;
pub(super) mod panorama;
pub(super) mod projectors;
pub(super) mod quads;
