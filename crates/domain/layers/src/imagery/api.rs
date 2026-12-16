//! The images in the scene of the public API (`map.addProjectedImage`, `map.addVideo`), declared once for every
//! binding: their options, their settings and the engine's calls behind them. Never compiled: wasm-facade reads it
//! (`wasm-facade.toml`), isard's TypeScript target writes the classes from it (`imagery/projected-image.api.ts`,
//! `imagery/video.api.ts`) over their hand-written bases (`imagery/scene-images.ts`: the photo read into an image, the
//! `<video>` element and its frames), which also hold their converters. Each is one layer of the engine
//! (`addSceneImage`), thrown from a camera or laid on a quad.

/// Throws a photo onto the scene from the camera that took it, as it saw it (an oblique aerial photo, a terrestrial
/// one, a historical survey over today's model): on the relief, the 3D Tiles, the extrusions and the models within its
/// angles of view and its range, hidden where it does not see, as a video from a camera (`addVideo`). Several are laid
/// in the order added, the last over the others. Shown once the photo is read (shrunk to 8192 pixels a side at most)
#[api(
    class,
    map_layer,
    method = "addProjectedImage",
    options = "ProjectedImageOptions",
    deps = "map: GeoMap",
    engine_add = "addSceneImage",
    base = "ProjectedImageBase",
    file = "imagery/projected-image.api.ts",
    converters = "./scene-images.ts",
    types = "imagery/module.api.ts: ProjectorCamera"
)]
impl ProjectedImage {
    /// The camera that took it: moved, or turned
    #[api(setting = "camera", convert = "sendCamera")]
    fn set_camera(#[api(ts = "ProjectorCamera")] camera: Page) {}

    /// 0 to 1
    #[api(setting = "opacity", engine = "setSceneImageOpacity", default = "1")]
    fn set_opacity(opacity: f32) {}

    /// The photo as read, once it is (an image bitmap, closed once the photo is removed)
    #[api(setting = "bitmap", convert = "sendFrame", internal)]
    fn set_bitmap(#[api(ts = "ImageBitmap | undefined")] bitmap: Option<Page>) {}
}

/// What `map.addProjectedImage` takes
#[api(options)]
pub struct ProjectedImageOptions {
    /// The photo: a URL (from another origin, it must allow it: CORS), an image of the page, a file or an image bitmap
    #[api(required, ts = "string | HTMLImageElement | Blob | ImageBitmap")]
    pub image: Option<Page>,
    /// The camera that took it: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden where it
    /// does not see
    #[api(required, ts = "ProjectorCamera")]
    pub camera: Option<Page>,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
}

/// A video in the scene. From a `camera`, thrown onto the scene as it saw it (a street camera's stream on the buildings
/// it sees, a drone's video on the relief, each frame from its camera of the video's KLV metadata: `klv`): on the
/// relief, the 3D Tiles, the extrusions and the models within its angles of view and its range, hidden where it does
/// not see: the relief within its range is loaded for it, wherever the view is (a camera off screen); the extrusions,
/// 3D Tiles and models hide only as the map loaded them for its view. On `corners`, laid on a quad in space (a screen,
/// a façade), hidden behind what stands before it. Its frames are copied as they come; its `element` is played,
/// paused and sought as any video
#[api(
    class,
    map_layer,
    method = "addVideo",
    options = "VideoOptions",
    deps = "map: GeoMap",
    engine_add = "addSceneImage",
    base = "VideoBase",
    file = "imagery/video.api.ts",
    converters = "./scene-images.ts",
    types = "imagery/module.api.ts: ProjectorCamera, KlvFrame; imagery/scene-images.ts: QuadCorners"
)]
impl Video {
    /// The packets of its metadata (MISB ST 0601), as soon as they are read: each frame thrown from the camera of the
    /// video's time. Undefined: none
    #[api(
        setting = "packets",
        convert = "sendPackets",
        companion = "packetsChanged",
        default = "Array.isArray(options.klv) ? options.klv : undefined"
    )]
    fn set_packets(#[api(ts = "readonly KlvFrame[] | undefined")] packets: Option<Page>) {}

    /// The camera it is thrown from, moved or turned (a video on a quad then thrown from it); undefined: on its quad,
    /// or from its metadata's cameras
    #[api(setting = "camera", convert = "sendCamera", companion = "cameraChanged")]
    fn set_camera(#[api(ts = "ProjectorCamera | undefined")] camera: Option<Page>) {}

    /// The quad it is laid on, its corners moved (a video thrown from a camera then laid on it); undefined: thrown
    /// from its camera
    #[api(setting = "corners", convert = "sendCorners", companion = "cornersChanged")]
    fn set_corners(#[api(ts = "QuadCorners | undefined")] corners: Option<Page>) {}

    /// 0 to 1
    #[api(setting = "opacity", engine = "setSceneImageOpacity", default = "1")]
    fn set_opacity(opacity: f32) {}
}

/// What `map.addVideo` takes: the video, and one of `camera`, `corners` or `klv`
#[api(options)]
pub struct VideoOptions {
    /// The video: an element of the page (its source a file, an HLS or WebRTC stream), or a URL played muted and
    /// looping. From another origin, it must allow it (CORS)
    #[api(required, ts = "HTMLVideoElement | string")]
    pub video: Option<Page>,
    /// The camera it is thrown from: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden where
    /// it does not see
    #[api(ts = "ProjectorCamera")]
    pub camera: Option<Page>,
    /// The quad it is laid on, hidden behind what stands before it
    #[api(ts = "QuadCorners")]
    pub corners: Option<Page>,
    /// Its metadata (MISB ST 0601), each frame thrown from the camera it was taken from as the video plays: the
    /// video's own MPEG-TS file or a stream of KLV packets (a URL, its bytes), or the packets read (`parseKlv`)
    #[api(ts = "string | ArrayBuffer | Uint8Array | readonly KlvFrame[]")]
    pub klv: Option<Page>,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
}
