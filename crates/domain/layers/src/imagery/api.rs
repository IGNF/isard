//! The images in the scene of the public API (`map.addProjectedImage`, `map.addVideo`, `map.addPanoramas`), declared
//! once for every binding: their options, their settings and the engine's calls behind them. Never compiled:
//! wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the classes from it
//! (`generated/imagery/projected-image.ts`, `generated/imagery/video.ts`, `generated/imagery/panoramas.ts`) over their
//! hand-written bases (`imagery/scene-images.ts`: the photo read into an image, the `<video>` element and its frames;
//! `imagery/panoramas.ts`: the panoramas' files read, their images downloaded, the walk's clicks, keys and wheel),
//! which also hold their converters. Each is one layer of the engine: an image thrown from a camera or laid on a quad
//! (`addSceneImage`), a set of panoramas showing one at a time (`addPanoramas`).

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
    file = "imagery/projected-image.ts",
    converters = "imagery/scene-images.ts",
    types = "generated/imagery/module.ts: ProjectorCamera"
)]
impl ProjectedImage {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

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
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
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
    file = "imagery/video.ts",
    converters = "imagery/scene-images.ts",
    types = "generated/imagery/module.ts: ProjectorCamera, KlvFrame; imagery/scene-images.ts: QuadCorners"
)]
impl Video {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// The bytes of its metadata (MISB ST 0601: the video's own MPEG-TS file or a stream of KLV packets alone), as
    /// soon as they are there (a URL's once downloaded), read by the engine: each frame thrown from the camera of the
    /// video's time. Undefined: none
    #[api(
        setting = "klvBytes",
        convert = "sendKlv",
        companion = "klvBytesChanged",
        default = "typeof options.klv === 'string' ? undefined : options.klv"
    )]
    fn set_klv_bytes(#[api(ts = "ArrayBuffer | Uint8Array | undefined")] bytes: Option<Page>) {}

    /// The packets the engine read from its metadata (`klvBytes`), in the order of their times: their time, the
    /// platform's attitude, the sensor's place, angles and fields of view. Undefined before they are read, and
    /// without a packet. Each call reads them from the engine again: keep them
    #[api(
        query = "sceneImagePackets",
        convert = "packetsOf",
        returns = "readonly KlvFrame[] | undefined"
    )]
    fn get_packets() {}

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
    /// video's own MPEG-TS file or a stream of KLV packets: a URL, or their bytes
    #[api(ts = "string | ArrayBuffer | Uint8Array")]
    pub klv: Option<Page>,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// Street-level panoramas projected onto the scene around the panorama shown: the oriented images of a vehicle's
/// cameras around each of its positions (Stereopolis, the iTowns immersive examples: `url`, `orientationsUrl`,
/// `calibrationUrl`), or 360° photos (`photos`, Panoramax's). Their files are read once added (`ready`), none shown
/// until `show`, which projects one onto the scene around it, or `enter`, the walk from panorama to panorama at street
/// level
#[api(
    class,
    map_layer,
    method = "addPanoramas",
    options = "PanoramaOptions",
    deps = "map: GeoMap",
    engine_add = "addPanoramas",
    base = "PanoramasBase",
    file = "imagery/panoramas.ts",
    converters = "imagery/panoramas.ts",
    types = "generated/imagery/module.ts: PanoramaPhoto"
)]
impl Panoramas {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// 0 to 1
    #[api(setting = "opacity", engine = "setPanoramaOpacity", default = "1")]
    fn set_opacity(opacity: f32) {}
}

/// What `map.addPanoramas` takes: a vehicle's calibrated cameras (`url`, `orientationsUrl`, `calibrationUrl`), or 360°
/// photos (`photos`)
#[api(options)]
pub struct PanoramaOptions {
    /// URL of an image: `{cameraId}` and `{panoId}` replaced by a camera's id and a panorama's
    pub url: Option<String>,
    /// GeoJSON points: each panorama's position, and its `id`, `heading`, `pitch`, `roll` (degrees, in the CRS's grid)
    /// in properties
    pub orientations_url: Option<String>,
    /// JSON array of the cameras: `id`, `rotation` (row-major), `position`, `projection`, `size`, `distortion`
    pub calibration_url: Option<String>,
    /// CRS of the positions (default the GeoJSON's `crs` member, else `EPSG:2154`)
    pub crs: Option<String>,
    /// Altitudes above the geoid (NGF-IGN69; IGN78 in Corsica), raised by the French geoid onto the IGN relief (default true in
    /// Lambert-93)
    pub geoid: Option<bool>,
    /// 360° photos instead, in the order of their walk: one equirectangular image each, where it was taken and the way
    /// its middle faces
    #[api(ts = "readonly PanoramaPhoto[]")]
    pub photos: Option<Page>,
    /// Radius of the sphere around the panorama its images are a backdrop on, metres (default 1000)
    pub background_distance: Option<f64>,
    /// 0 to 1 (default 1)
    pub opacity: Option<f32>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// A photo in the scene
#[api(class, map_methods)]
impl PhotoMethods {
    /// A photo standing where it was taken, facing its way (see `PhotoOptions`): flat on a frame across its field of
    /// view, a 360° one on a band round its camera; resolves once its image is read
    #[api(
        function = "addPhoto",
        from = "imagery/photo.ts",
        returns = "Promise<ModelLayer>",
        python = false
    )]
    fn add_photo(options: PhotoOptions) {}
}

/// The options of `GeoMap.addPhoto`: a photo standing where it was taken, facing its way, its surface's shape
/// (`PhotoShape`: flat or 360°, field of view, height, distance) made by isard's Rust (`isard-layers::imagery::photo`)
#[api(interface, types = "generated/imagery/module.ts: PhotoShape")]
pub struct PhotoOptions {
    /// Where the photo goes among the layers
    #[api(flatten, ts = "Placement")]
    pub placement: Page,
    /// Its surface's shape, what is left out the default's
    #[api(flatten, ts = "Partial<PhotoShape>")]
    pub shape: PhotoShape,
    /// The image (JPEG or PNG); or its bytes (`data`)
    pub url: Option<String>,
    #[api(ts = "ArrayBuffer | ArrayBufferView<ArrayBuffer>")]
    pub data: Option<Page>,
    /// Where it was taken
    #[api(ts = "LonLat")]
    pub lon_lat: Page,
    /// Degrees clockwise from the north of the photo's middle (0 by default)
    pub heading: Option<f64>,
}
