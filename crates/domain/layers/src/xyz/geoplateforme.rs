//! The Géoplateforme's rasters (IGN, France; open, no key): a layer of its WMTS or of its WMS as a tile template, the
//! levels of its WMTS's tile matrix sets, and its raster basemaps by name. The SDK's `geoplateformeWmts` and
//! `geoplateformeWms` and its basemaps (`basemap: 'ign-ortho'`, `hillshade`) through the map module, the native app's
//! basemap directly.

use super::tile_matrix_set::{TileMatrix, TileMatrixSet};
use isard_system::url::component;

/// The template of a layer of the Géoplateforme's WMTS in tile matrix set `matrix_set`: `{z}`, `{x}`, `{y}` filled by
/// `crate::tile_template::tile_url`. The layer names are those of its capabilities
/// (<https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetCapabilities>)
#[must_use]
pub fn wmts_template(layer: &str, format: &str, style: &str, matrix_set: &str) -> String {
    format!(
        "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&STYLE={}&TILEMATRIXSET={}\
&TILEMATRIX={{z}}&TILEROW={{y}}&TILECOL={{x}}&LAYER={}&FORMAT={format}",
        component(style),
        component(matrix_set),
        component(layer)
    )
}

/// The template of layers of the Géoplateforme's WMS (raster, `wms-r`): a `GetMap` of each tile's box `{bbox}`,
/// transparent where empty. In EPSG:3857, 256 px images; in another `crs`, the box of each tile in it at the tile's
/// size (`{width}`, `{height}`), EPSG:4326 asked for as CRS:84, the same with the longitude first
#[must_use]
pub fn wms_template(layers: &str, format: &str, styles: &str, crs: &str) -> String {
    let asked = if crs == "EPSG:4326" { "CRS:84" } else { crs };
    let size = if crs == "EPSG:3857" {
        "WIDTH=256&HEIGHT=256"
    } else {
        "WIDTH={width}&HEIGHT={height}"
    };

    format!(
        "https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&CRS={asked}&BBOX={{bbox}}&{size}\
&TRANSPARENT=TRUE&LAYERS={}&STYLES={}&FORMAT={format}",
        component(layers),
        component(styles)
    )
}

/// The levels of one of the Géoplateforme's tile matrix sets that the map knows without its capabilities
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixSet {
    /// Web Mercator (`PM`, all its levels to 19, or some: `PM_0_18`)
    Mercator {
        /// Its first level
        first: u8,
        /// Its deepest level
        deepest: u8,
    },
    /// The Lambert-93 sets of 5 and 10 cm (`2154_10cm_6_20`, `2154_5cm_6_22`: one pyramid, 209 715.2 m per pixel at
    /// level 0, halved at each level)
    Lambert93 {
        /// Its first level
        first: u8,
        /// Its deepest level
        deepest: u8,
    },
}

/// The levels of the tile matrix set `name`; none for a set whose grid only its capabilities give (`wmtsGrid`)
#[must_use]
pub fn matrix_set(name: &str) -> Option<MatrixSet> {
    let levels = |rest: &str| -> Option<(u8, u8)> {
        let (first, deepest) = rest.split_once('_')?;

        Some((first.parse().ok()?, deepest.parse().ok()?))
    };

    if name == "PM" {
        return Some(MatrixSet::Mercator { first: 0, deepest: 19 });
    }
    if let Some((first, deepest)) = name.strip_prefix("PM_").and_then(levels) {
        return Some(MatrixSet::Mercator { first, deepest });
    }

    let lambert = name
        .strip_prefix("2154_5cm_")
        .or_else(|| name.strip_prefix("2154_10cm_"))
        .and_then(levels);

    lambert.map(|(first, deepest)| MatrixSet::Lambert93 { first, deepest })
}

/// France's longitudes and latitudes (west, south, east, north): what the Géoplateforme's Lambert-93 layers cover
pub const FRANCE: [f64; 4] = [-5.5, 41.0, 10.0, 51.5];

/// The Lambert-93 tile matrix set `name` of the Géoplateforme, levels `first` to `deepest` (`MatrixSet::Lambert93`):
/// 256-pixel tiles, 209 715.2 m a pixel at level 0, halved at each level, from the corner (0, 12 000 000); `{z}` the
/// level. Over `FRANCE`, in EPSG:2154
#[must_use]
pub fn lambert93_grid(name: &str, first: u8, deepest: u8) -> TileMatrixSet {
    let matrices = (first..=deepest)
        .map(|level| TileMatrix {
            id: level.to_string(),
            resolution: 209_715.2 / f64::from(1u32 << level.min(31)),
            resolution_y: None,
            origin: [0.0, 12_000_000.0],
            tile_width: 256.0,
            tile_height: 256.0,
            matrix_width: None,
            matrix_height: None,
            limits: None,
        })
        .collect();

    TileMatrixSet {
        crs: "EPSG:2154".to_owned(),
        matrices,
        bounds: Some(FRANCE),
        name: Some(name.to_owned()),
    }
}

/// A raster basemap of the Géoplateforme: its WMTS layer in Web Mercator and how it is shown
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basemap {
    /// Its WMTS layer
    pub layer: &'static str,
    /// Its images' format
    pub format: &'static str,
    /// Its saturation (0 grey, 1 as served)
    pub saturation: f32,
    /// Its first level
    pub min_zoom: u8,
    /// Its deepest level
    pub max_zoom: u8,
    /// The color of the globe under its tiles (the sea, seen past them: the polar caps), RGB 0-1; none for an overlay
    pub sea: Option<[f64; 3]>,
}

impl Basemap {
    /// Its tile template
    #[must_use]
    pub fn template(&self) -> String {
        wmts_template(self.layer, self.format, "normal", "PM")
    }
}

/// PLAN IGN, the Géoplateforme's map
const PLAN: Basemap = Basemap {
    layer: "GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2",
    format: "image/png",
    saturation: 1.0,
    min_zoom: 0,
    max_zoom: 19,
    sea: Some([0.667, 0.835, 0.914]),
};

/// The IGN's hillshade, grey on transparent, zooms 6 to 17 (the map's `hillshade`)
pub const HILLSHADE: Basemap = Basemap {
    layer: "IGNF_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW",
    min_zoom: 6,
    max_zoom: 17,
    sea: None,
    ..PLAN
};

/// The Géoplateforme's raster basemap `name` (`ign-plan`, `ign-plan-grey`, `ign-ortho`); none for another
#[must_use]
pub fn basemap(name: &str) -> Option<Basemap> {
    match name {
        "ign-plan" => Some(PLAN),
        "ign-plan-grey" => Some(Basemap {
            saturation: 0.0,
            sea: Some([0.792, 0.792, 0.792]),
            ..PLAN
        }),
        "ign-ortho" => Some(Basemap {
            layer: "ORTHOIMAGERY.ORTHOPHOTOS",
            format: "image/jpeg",
            sea: Some([0.039, 0.231, 0.349]),
            ..PLAN
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wmts_layer_s_template_names_its_layer_set_and_format() {
        assert_eq!(
            basemap("ign-ortho").map(|b| b.template()).as_deref(),
            Some(
                "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&STYLE=normal&TILEMATRIXSET=PM\
&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&FORMAT=image/jpeg"
            )
        );
        assert_eq!(basemap("osm-positron"), None);
    }

    #[test]
    fn a_wms_template_asks_for_its_crs_at_the_tile_s_size() {
        let mercator = wms_template("CADASTRALPARCELS.PARCELLAIRE_EXPRESS", "image/png", "", "EPSG:3857");

        assert!(mercator.contains("CRS=EPSG:3857&BBOX={bbox}&WIDTH=256&HEIGHT=256&TRANSPARENT=TRUE"));
        assert!(wms_template("X", "image/png", "", "EPSG:4326").contains("CRS=CRS:84"));
        assert!(wms_template("X", "image/png", "", "EPSG:2154").contains("WIDTH={width}&HEIGHT={height}"));
    }

    #[test]
    fn the_known_matrix_sets_give_their_levels() {
        assert_eq!(matrix_set("PM"), Some(MatrixSet::Mercator { first: 0, deepest: 19 }));
        assert_eq!(
            matrix_set("PM_6_16"),
            Some(MatrixSet::Mercator { first: 6, deepest: 16 })
        );
        assert_eq!(
            matrix_set("2154_10cm_6_20"),
            Some(MatrixSet::Lambert93 { first: 6, deepest: 20 })
        );
        assert_eq!(matrix_set("2154_10m_0_14"), None);
        assert_eq!(matrix_set("WGS84G"), None);
    }

    #[test]
    fn a_lambert93_level_halves_the_pixel_of_the_one_above_from_the_same_corner() {
        let matrices = lambert93_grid("2154_10cm_6_7", 6, 7).matrices;

        assert_eq!(matrices.len(), 2);
        assert_eq!(matrices[0].id, "6");
        assert!((matrices[0].resolution - 3_276.8).abs() < 1e-9);
        assert!((matrices[1].resolution - 1_638.4).abs() < 1e-9);
        assert_eq!(matrices[1].origin, [0.0, 12_000_000.0]);
    }
}
