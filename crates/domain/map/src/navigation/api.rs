//! The map's camera methods of the public API (`map.setCamera`, `flyTo`, `fitBounds`…), declared once for every
//! binding: each one the engine's call behind it, which takes the page's values as they are (`Partial<Camera>`, the
//! options) and moves the camera through the navigation. Never compiled: wasm-facade reads it (`wasm-facade.toml`),
//! isard's TypeScript target writes the methods into `GeoMap`'s generated base (`map.api.ts`). The types named here
//! (`Camera`, `FlyToOptions`…) are declared with the engine's calls (`legacy/crates/renderers/wgpu/src/engine`).

/// `GeoMap`'s camera
#[api(
    class,
    map_methods,
    types = "AnimationOptions, Camera, FirstPersonView, FitBoundsOptions, FitBox, FlyToOptions"
)]
impl CameraMethods {
    /// The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees); while the collisions hold it
    /// off what is in the way, the pitch and zoom asked for
    #[api(engine = "camera", returns = "Camera")]
    fn get_camera() {}

    /// Puts the camera at once where `camera` says, what it leaves out kept: stops a flight, leaves a street-level
    /// view, and the camera keeps this center as the relief comes in
    #[api(engine = "setCamera")]
    fn set_camera(#[api(ts = "Partial<Camera>")] camera: Camera) {}

    /// Animated move to a camera: over `duration` milliseconds (or the options), ease-out by default, the bearing
    /// turning the shortest way round; the destination's tiles load during the move (as Cesium does)
    #[api(engine = "easeTo")]
    fn ease_to(
        #[api(ts = "Partial<Camera>")] camera: Camera,
        #[api(ts = "number | AnimationOptions", optional)] options: AnimationOptions,
    ) {
    }

    /// Flight to a camera that zooms out on its way and back in (van Wijk and Nuij's optimal path, as MapLibre's
    /// `flyTo`): long moves stay readable. Pitch and bearing follow the progress
    #[api(engine = "flyTo")]
    fn fly_to(
        #[api(ts = "Partial<Camera>")] camera: Camera,
        #[api(ts = "FlyToOptions", optional)] options: FlyToOptions,
    ) {
    }

    /// Moves the camera to frame a box: a ground box (`[west, south, east, north]`), or a box in space (a building, a
    /// pipe underground: `{ bounds, bottom, top }`, altitudes in metres), all its corners within the canvas less the
    /// padding, at the pitch and bearing given (default the current ones); an ease, a flight with `fly`, a jump with
    /// `duration: 0`. Throws for a box that is not one (west past east, south past north)
    #[api(engine = "fitBounds")]
    fn fit_bounds(
        #[api(ts = "FitBox | FitBox['bounds']")] fit: FitBox,
        #[api(ts = "FitBoundsOptions", optional)] options: FitBoundsOptions,
    ) {
    }

    /// Longitudes and latitudes the view covers on the ground: `[west, south, east, north]`
    #[api(
        engine = "bounds",
        returns = "[west: number, south: number, east: number, north: number]"
    )]
    fn get_bounds() {}

    /// The street-level eye, if the camera is one (`setFirstPerson`)
    #[api(engine = "getFirstPerson", returns = "Required<FirstPersonView> | undefined")]
    fn get_first_person() {}

    /// Puts the camera at street level: an eye `height` metres above the ground, looking `bearing` and `pitch`, the
    /// drag turning it around (the wheel narrows or widens its field of view); undefined gives back the camera turning
    /// around a point, above where the eye stood, facing the same way
    #[api(engine = "setFirstPerson")]
    fn set_first_person(#[api(ts = "FirstPersonView | undefined")] view: FirstPersonView) {}
}
