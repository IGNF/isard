//! What `map.addSplats` takes, declared once for every binding. Never compiled: wasm-facade reads it
//! (`wasm-facade.toml`), isard's TypeScript target writes it next to the 3D Tiles layer it makes
//! (`generated/city/tiles3d.ts`). Its placing fields are read by `Placement`, which gives their defaults.

/// How a file of splats is placed (`map.addSplats`)
#[api(options)]
pub struct SplatsOptions {
    /// URL of the file: SOG (`.sog`, versions 2 and 3)
    #[api(required)]
    pub url: String,
    /// Where the scene's origin stands: longitude, latitude (degrees), height over the ellipsoid (metres, 0 if left out)
    #[api(required, ts = "[lon: number, lat: number, height?: number]")]
    pub position: Vec<f64>,
    /// Degrees the scene's x axis is turned by, clockwise as a compass turns (0: x east, 90: x south)
    pub heading: Option<f64>,
    /// Metres a unit of the scene (1 by default)
    pub scale: Option<f64>,
    /// The scene's up axis: `'y'` (glTF's, PlayCanvas's: the default), `'-y'` (the 3DGS trainers' and COLMAP's, y down)
    /// or `'z'`
    #[api(ts = "'y' | '-y' | 'z' | undefined")]
    pub up: Option<Up>,
    /// The radius of the scene in its units, for the camera to know when it is in view (100 by default)
    pub radius: Option<f64>,
    /// 0 to 1
    pub opacity: Option<f32>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}
