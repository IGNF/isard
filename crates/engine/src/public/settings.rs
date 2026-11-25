//! The map's settings changed after its creation: each one an option of the map (`GeoMapOptions`), a setter (and a
//! getter where the map keeps the value as given), the engine's call behind it; the bindings take the option again
//! when it changes (`<IsardMap>`'s prop, `<isard-map>`'s attribute)

use super::types::Color;

/// The camera's limits and the color behind the map, as the map keeps them (its `settings`)
#[cfg_attr(isard_api, api(settings))]
pub struct MapSettings {
    /// Lowest zoom the camera goes down to (default 0)
    #[cfg_attr(
        isard_api,
        api(
            default = "0",
            store = "zoomRange[0]",
            engine = "setZoomRange",
            spread = "zoomRange",
            getter
        )
    )]
    pub min_zoom: f64,
    /// Highest zoom the camera goes up to (default 22)
    #[cfg_attr(
        isard_api,
        api(
            default = "22",
            store = "zoomRange[1]",
            engine = "setZoomRange",
            spread = "zoomRange",
            getter
        )
    )]
    pub max_zoom: f64,
    /// Highest pitch, degrees, up to 85 (default 70)
    #[cfg_attr(isard_api, api(default = "70", store = "maxPitch", engine = "setMaxPitch", getter))]
    pub max_pitch: f64,
    /// Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth)
    #[cfg_attr(
        isard_api,
        api(
            store = "background",
            convert = "rgb",
            engine = "setBackground",
            spread = "background"
        )
    )]
    pub background: Color,
}
