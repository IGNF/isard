//! A relief's options (`setTerrain`'s: a named model, a URL and its encoding or format, several sources composed)
//! turned into where its altitudes come from (`source::ReliefSource`), its finest level, whether the geoid raises it
//! and its credits. The models isard knows by name: on the Earth the Terrain Tiles of AWS (worldwide, Terrarium PNGs)
//! by default, or the IGN's terrain model (France, raised by the geoid); NASA's on the Moon and Mars.

use super::MAX_LEVEL;
use super::composed::{Extent, TerrainMode};
use super::dted;
use super::encodings::Encoding;
use super::source::{Altitudes, ReliefSource, Source};
use crate::maplibre_style::known_styles;
use crate::xyz::archive::geopackage::elevations::{self, is_geopackage};
use crate::xyz::cog::{self, is_cog};
use glam::DVec2;
use isard_geodesy::body::Body;
use serde::Deserialize;

/// The IGN terrain model (RGE ALTI and its fill-ins, France), raw altitudes in metres from the Géoplateforme's WMS
pub const IGN_TERRAIN: &str = "https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap\
&LAYERS=ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES&STYLES=&CRS=EPSG:3857&BBOX={bbox}&WIDTH=256&HEIGHT=256\
&FORMAT=image/x-bil;bits=32";
/// The Terrain Tiles of AWS's open data registry, worldwide (SRTM, EU-DEM, GMTED… merged by Mapzen), Terrarium PNGs of
/// 256 px, altitudes above the mean sea level; served to level 15, isard stops at 14, finer than their data (30 m in
/// most places)
const TERRAIN_TILES: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";
const TERRAIN_TILES_MAX_LEVEL: u8 = 14;
const TERRAIN_TILES_CREDITS: &str =
    "<a href=\"https://github.com/tilezen/joerd/blob/master/docs/attribution.md\">Terrain Tiles</a> (Mapzen, AWS)";
/// The relief of the Moon and Mars by default: NASA's Trek image services (`ArcGIS`), raw 32-bit altitudes in metres
/// asked for in the body's Mercator. The Moon: LOLA's global model, 128 pixels per degree (237 m); Mars: MOLA's, 128
/// and 64 pixels per degree merged (463 m), above the areoid
const MOON_TERRAIN: (&str, &str) = (
    "https://trek.nasa.gov/moon/trekarcgis/rest/services/LRO_LOLA_DEM_Global_128ppd_v04/ImageServer",
    "<a href=\"https://trek.nasa.gov/moon/\">NASA Moon Trek</a>: LOLA terrain model, NASA/GSFC/MIT",
);
const MARS_TERRAIN: (&str, &str) = (
    "https://trek.nasa.gov/mars/trekarcgis/rest/services/mola128_mola64_merge_90Nto90S_SimpleC_clon0/ImageServer",
    "<a href=\"https://trek.nasa.gov/mars/\">NASA Mars Trek</a>: MOLA terrain model, NASA/JPL/GSFC",
);
/// Their deepest level: 128 pixels a degree are 46 080 round the body, fewer than level 8's 65 536
const BODY_TERRAIN_MAX_LEVEL: u8 = 8;

/// The Earth's named terrain models. `'terrain-tiles'`: worldwide, the Terrain Tiles of AWS's open data registry
/// (SRTM, EU-DEM, GMTED… merged by Mapzen, 30 m in most places), what is below sea level raised to 0: the sea floor,
/// but also the land there (the Dead Sea's shore, polders). `'ign'`: France,
/// the IGN's RGE ALTI from the Géoplateforme (1 to 5 m), raised by the French geoid to heights above the ellipsoid.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(isard_api, api(union, rename_all = "kebab-case"))]
pub enum TerrainModel {
    /// Worldwide: the Terrain Tiles of AWS
    TerrainTiles,
    /// France: the IGN's RGE ALTI, raised by the geoid
    Ign,
}

/// A file of altitudes read whole or by ranges rather than as tiles: a Cloud-Optimized GeoTIFF, a DTED cell, a
/// `GeoPackage`
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase"))]
pub enum TerrainFormat {
    /// A Cloud-Optimized `GeoTIFF`: its first sample, altitudes in metres (`xyz::cog`)
    Cog,
    /// A DTED cell
    Dted,
    /// A `GeoPackage`'s elevations: its first table of the tiled gridded coverage extension (OGC 17-066r1), in metres
    Geopackage,
}

/// How tiles encode their altitudes: `'float32'`, raw little-endian floats (`image/x-bil;bits=32`, an `ArcGIS` raw
/// grid); `'terrarium'`, the colors of a PNG, `R × 256 + G + B / 256 - 32768`; `'mapbox'`, those of Terrain-RGB,
/// `(R × 65536 + G × 256 + B) / 10 - 10000`
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase"))]
pub enum TerrainEncoding {
    /// Raw little-endian floats (`image/x-bil;bits=32`, an `ArcGIS` raw grid)
    #[default]
    Float32,
    /// `R × 256 + G + B / 256 - 32768`
    Terrarium,
    /// Terrain-RGB: `(R × 65536 + G × 256 + B) / 10 - 10000`
    Mapbox,
}

/// A polygon a source keeps to (`GeoJSON`: its positions longitude, latitude, maybe a height)
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", content = "coordinates")]
pub enum Mask {
    /// Its rings, the outer one first
    Polygon(Vec<Vec<Vec<f64>>>),
    /// Its polygons
    MultiPolygon(Vec<Vec<Vec<Vec<f64>>>>),
}

/// A source of relief: a model, the altitudes of a `url`, or a constant `height`, where it applies (`bounds`, `mask`) and how (`mode`)
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(isard_api, api(interface))]
pub struct TerrainSource {
    /// One of the Earth's named models (default `'terrain-tiles'` on the Earth, without `url` or `height`)
    pub model: Option<TerrainModel>,
    /// The index of the application's loader that reads it, among those given with the options
    #[cfg_attr(isard_api, api(internal))]
    pub loader: Option<usize>,
    /// The index of the grid of a COG or a `GeoPackage`, among those given with the options (what reads its file's head)
    #[cfg_attr(isard_api, api(internal))]
    pub file_grid: Option<usize>,
    /// Altitudes of 256 × 256 tiles in `encoding`: a WMS `GetMap` URL with {bbox} (EPSG:3857 on the Earth, the body's
    /// Mercator metres elsewhere: the sphere of its radius), a tile URL with {z}, {x} and {y}, or an `ArcGIS` image
    /// service (a URL ending in `/ImageServer`), asked for raw altitudes in the body's Mercator, or a Cloud-Optimized
    /// GeoTIFF (`.tif`, `.tiff`: its first sample, metres, read by range requests in any CRS), or a DTED cell (`.dt0`,
    /// `.dt1`, `.dt2`: levels 0 to 2, read whole; one degree, `sources` for several), or a `GeoPackage` (`.gpkg`: its
    /// first table of elevations, metres, read by range requests in its own CRS) (default: the `model`'s; on the
    /// Moon and Mars, NASA's Trek LOLA and MOLA models)
    pub url: Option<String>,
    /// The CRS of a COG or `GeoPackage` `url` whose CRS is not built in (`proj4('EPSG:2056')`, or a name registered); read by the page
    #[cfg_attr(isard_api, api(ts = "CrsLike"))]
    #[serde(skip)]
    pub crs: Option<String>,
    /// How the tiles of `url` encode their altitudes (default `'float32'`); `'terrarium'` and `'mapbox'` take a URL
    /// with {z}, {x} and {y}
    pub encoding: Option<TerrainEncoding>,
    /// What `url` is when its extension does not say (a `blob:` URL of a file dropped on the page)
    pub format: Option<TerrainFormat>,
    /// Credits of its altitudes (HTML), shown while the relief is on the map (default its model's)
    pub attribution: Option<String>,
    /// A constant in metres instead of a model: an altitude (a platform, a pit's floor), or with `'add'` and
    /// `'subtract'` a height or a depth
    pub height: Option<f64>,
    /// Finest level of its tiles, up to 15; finer, its tiles of this level are interpolated (default the model's: 14
    /// for the Terrain Tiles, 8 for the Moon's and Mars's; else 15). The relief starts at level 6 on the Earth, coarser
    /// on bodies of a larger relief for their size (3 on the Moon and Mars)
    pub max_zoom: Option<u8>,
    /// Where it applies: west, south, east, north in degrees (default everywhere)
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))]
    pub bounds: Option<[f64; 4]>,
    /// Where it applies: within a polygon (its holes left out)
    #[cfg_attr(isard_api, api(ts = "Extract<Geometry, { type: 'Polygon' | 'MultiPolygon' }>"))]
    pub mask: Option<Mask>,
    /// How it lays its altitudes over those before it (default `'replace'`)
    pub mode: Option<TerrainMode>,
}

/// The relief under the basemap (`map.setTerrain`): one source (a model, a URL) or several composed, its
/// exaggeration, the geoid raising it
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(isard_api, api(interface))]
pub struct TerrainOptions {
    /// Its one source
    #[serde(flatten)]
    #[cfg_attr(isard_api, api(flatten))]
    pub source: TerrainSource,
    /// Vertical exaggeration, 1 for the true relief (default 1)
    pub exaggeration: Option<f64>,
    /// Several sources composed in order, each laid over those before it where it has altitudes, within its bounds
    /// and mask: a finer model over an area, a bathymetry under the land, a pit dug, a project's earthworks. The
    /// layers on the relief and `elevationAt` follow the composed surface. With sources, `model`, `url`, `crs` and
    /// `encoding` are unused
    #[cfg_attr(isard_api, api(ts = "TerrainSource[]"))]
    pub sources: Vec<TerrainSource>,
    /// Altitudes over France, mainland and overseas, raised by the height of the IGN's geoid (0 away from France), to
    /// heights above the ellipsoid (those of 3D Tiles); false keeps the altitudes as served (NGF-IGN69 for the IGN's)
    /// (default true for the `'ign'` model, or `sources` with it; false otherwise)
    pub geoid: Option<bool>,
}

/// What `setTerrain` takes: the body's relief (`true`), one of the Earth's models by name, or the relief's options
#[derive(Deserialize)]
#[serde(untagged)]
enum Terrain {
    Default(bool),
    Model(TerrainModel),
    Options(Box<TerrainOptions>),
}

impl TerrainOptions {
    /// The relief `setTerrain` asks for, from its JSON (`true`, a model's name or the options); none for `false`
    ///
    /// # Errors
    ///
    /// The text is not the JSON of a relief
    pub fn from_json(json: &str) -> Result<Option<Self>, String> {
        let terrain = serde_json::from_str(json).map_err(|_| format!("the relief's options: not a relief ({json})"))?;

        Ok(match terrain {
            Terrain::Default(false) => None,
            Terrain::Default(true) => Some(Self::default()),
            Terrain::Model(model) => Some(Self {
                source: TerrainSource {
                    model: Some(model),
                    ..TerrainSource::default()
                },
                ..Self::default()
            }),
            Terrain::Options(options) => Some(*options),
        })
    }
}

/// A relief resolved from its options
pub struct Resolved {
    /// Where its altitudes come from
    pub source: ReliefSource,
    /// Its finest level
    pub max_z: u8,
    /// Whether its altitudes are raised by the geoid, when asked or its model's
    pub geoid: bool,
    /// The credits of its models
    pub credits: Vec<String>,
}

/// One source resolved: where its altitudes come from, its finest level, whether its model takes the geoid, its credits
struct Resolution {
    altitudes: Altitudes,
    max_z: u8,
    geoid: bool,
    credits: Option<String>,
}

/// A relief from its options on `body`
///
/// # Errors
///
/// A body without a model of its own and no URL, a PNG encoding without a tile template, a COG without its grid
pub fn resolve(options: &TerrainOptions, body: &Body) -> Result<Resolved, String> {
    // One source that applies everywhere is the relief itself; one within bounds or a mask, or a height, a composition
    let one = &options.source;
    let composed = !options.sources.is_empty()
        || one.bounds.is_some()
        || one.mask.is_some()
        || one.mode.is_some()
        || one.height.is_some();
    let given = if options.sources.is_empty() {
        std::slice::from_ref(one)
    } else {
        &options.sources
    };
    let mut sources = Vec::with_capacity(given.len());
    let (mut geoid, mut credits) = (false, Vec::<String>::new());

    for given in given {
        // A constant height is a source of its own, unless the source names a model or a URL
        let resolution = match given.height {
            Some(height) if given.url.is_none() && given.model.is_none() => Resolution {
                altitudes: Altitudes::Height(height),
                max_z: MAX_LEVEL,
                geoid: false,
                credits: None,
            },
            _ => resolve_source(given, body)?,
        };

        geoid |= resolution.geoid;
        credits.extend(resolution.credits.filter(|c| !credits.contains(c)));
        sources.push(Source {
            max_z: resolution.max_z,
            altitudes: resolution.altitudes,
            extent: extent(given),
            mode: given.mode.unwrap_or(TerrainMode::Replace),
        });
    }

    // A height has no level of its own; alone, its bounds and mask are drawn as finely as a relief is, and without
    // them it is flat at any level
    let is_bounded = sources.iter().any(|s| s.extent != Extent::default());
    let finest = sources
        .iter()
        .filter(|s| !matches!(s.altitudes, Altitudes::Height(_)))
        .map(|s| s.max_z)
        .max()
        .unwrap_or(if is_bounded { MAX_LEVEL } else { 0 });

    Ok(Resolved {
        source: ReliefSource::new(sources, composed, body),
        max_z: options.source.max_zoom.unwrap_or(finest),
        geoid: options.geoid.unwrap_or(geoid),
        credits,
    })
}

/// One source from its options, credited as its model is unless it says its own credits
fn resolve_source(options: &TerrainSource, body: &Body) -> Result<Resolution, String> {
    let mut resolution = model(options, body)?;

    if let Some(credits) = &options.attribution {
        resolution.credits = Some(credits.clone());
    }

    Ok(resolution)
}

/// One source from its options: a model by name, else the altitudes of its URL as its format or encoding says
fn model(options: &TerrainSource, body: &Body) -> Result<Resolution, String> {
    let earth = body.is_earth();

    if let Some(loader) = options.loader {
        return Ok(Resolution {
            altitudes: Altitudes::Loader(loader),
            max_z: options.max_zoom.unwrap_or(MAX_LEVEL),
            geoid: false,
            credits: None,
        });
    }
    if options.url.is_none() && earth {
        return Ok(if options.model == Some(TerrainModel::Ign) {
            Resolution {
                altitudes: Altitudes::Grid(IGN_TERRAIN.to_owned()),
                max_z: options.max_zoom.unwrap_or(MAX_LEVEL),
                geoid: true,
                credits: known_styles::credits("IGN_ATTRIBUTION"),
            }
        } else {
            Resolution {
                altitudes: Altitudes::Encoded {
                    url: TERRAIN_TILES.to_owned(),
                    encoding: Encoding::Terrarium,
                    // What is below sea level raised to it, so that the oceans stay flat under the basemap's water;
                    // the altitudes alone do not tell the sea floor from the land below the sea
                    floor: Some(0.0),
                },
                max_z: options.max_zoom.unwrap_or(TERRAIN_TILES_MAX_LEVEL),
                geoid: false,
                credits: Some(TERRAIN_TILES_CREDITS.to_owned()),
            }
        });
    }

    let preset = body_terrain(body);
    let Some(url) = options.url.clone().or_else(|| preset.map(|(url, _)| url.to_owned())) else {
        return Err("the relief of this body needs a url".into());
    };
    let preset = preset.filter(|_| options.url.is_none());
    let format = options
        .format
        .or_else(|| dted::is_dted(&url).then_some(TerrainFormat::Dted))
        .or_else(|| is_cog(&url).then_some(TerrainFormat::Cog))
        .or_else(|| is_geopackage(&url).then_some(TerrainFormat::Geopackage));

    match format {
        Some(file @ (TerrainFormat::Cog | TerrainFormat::Geopackage)) => match options.file_grid {
            Some(grid) => Ok(Resolution {
                altitudes: Altitudes::File {
                    grid,
                    tiles: tiles_of_file(file, &url),
                    url,
                },
                max_z: options.max_zoom.unwrap_or(MAX_LEVEL),
                geoid: false,
                credits: None,
            }),
            None => Err(format!("a relief of a file without its grid ({url})")),
        },
        // A DTED cell: read whole, its tiles sampled from it
        Some(TerrainFormat::Dted) => Ok(Resolution {
            max_z: options.max_zoom.unwrap_or_else(|| dted::max_level(&url)),
            altitudes: Altitudes::Dted(url),
            geoid: false,
            credits: None,
        }),
        None => {
            let image_server = is_image_server(&url);
            let max_z = options
                .max_zoom
                .unwrap_or_else(|| preset.map_or(MAX_LEVEL, |_| BODY_TERRAIN_MAX_LEVEL));
            let encoding = match options.encoding.unwrap_or_default() {
                TerrainEncoding::Float32 => None,
                TerrainEncoding::Terrarium => Some(Encoding::Terrarium),
                TerrainEncoding::Mapbox => Some(Encoding::Mapbox),
            };
            let altitudes = match encoding {
                None if image_server => Altitudes::Grid(image_server_terrain(&url, earth, body.radius)),
                None => Altitudes::Grid(url),
                // PNG encodings are fetched tile by tile: a {bbox} or an image service would be fetched as it is
                Some(encoding) if image_server || !["{z}", "{x}", "{y}"].iter().all(|p| url.contains(p)) => {
                    let name = if encoding == Encoding::Terrarium {
                        "terrarium"
                    } else {
                        "mapbox"
                    };

                    return Err(format!(
                        "the '{name}' terrain encoding takes a tile URL with {{z}}, {{x}} and {{y}} ({url})"
                    ));
                }
                Some(encoding) => Altitudes::Encoded {
                    url,
                    encoding,
                    floor: None,
                },
            };

            Ok(Resolution {
                altitudes,
                max_z,
                geoid: false,
                // NASA's credits for its models
                credits: preset.map(|(_, credits)| credits.to_owned()),
            })
        }
    }
}

/// The template of the tiles of the file at `url`, of a `format` read in its own grid
fn tiles_of_file(format: TerrainFormat, url: &str) -> String {
    match format {
        TerrainFormat::Geopackage => elevations::template(url),
        _ => cog::template(url),
    }
}

/// The relief of a body by default: the Moon's and Mars' (by their radius), none for the others
fn body_terrain(body: &Body) -> Option<(&'static str, &'static str)> {
    if body.radius == Body::MOON.radius {
        Some(MOON_TERRAIN)
    } else if body.radius == Body::MARS.radius {
        Some(MARS_TERRAIN)
    } else {
        None
    }
}

/// Whether a URL is an `ArcGIS` image service's (ending in `/ImageServer`)
fn is_image_server(url: &str) -> bool {
    url.trim_end_matches('/').ends_with("/ImageServer")
}

/// The `exportImage` template of an `ArcGIS` image service for the relief: 256 × 256 raw 32-bit floats (`bsq`, followed
/// by its validity mask) of the box `{bbox}` in the Mercator of the body. On the Earth, Web Mercator (EPSG:3857);
/// elsewhere, a Mercator on the sphere of `radius` metres (Web Mercator's own formulas), given in WKT
fn image_server_terrain(url: &str, earth: bool, radius: f64) -> String {
    let crs = if earth {
        "3857".to_owned()
    } else {
        let wkt = format!(
            "PROJCS[\"Mercator\",GEOGCS[\"GCS\",DATUM[\"D\",SPHEROID[\"S\",{radius},0]],PRIMEM[\"Reference_Meridian\",0],\
UNIT[\"Degree\",0.0174532925199433]],PROJECTION[\"Mercator\"],PARAMETER[\"False_Easting\",0],\
PARAMETER[\"False_Northing\",0],PARAMETER[\"Central_Meridian\",0],PARAMETER[\"Standard_Parallel_1\",0],\
UNIT[\"Meter\",1]]"
        );

        isard_system::url::component(&serde_json::json!({ "wkt": wkt }).to_string())
    };
    let base = url.strip_suffix('/').unwrap_or(url);

    format!("{base}/exportImage?f=image&format=bsq&pixelType=F32&size=256,256&bboxSR={crs}&imageSR={crs}&bbox={{bbox}}")
}

/// Where a source applies
fn extent(options: &TerrainSource) -> Extent {
    let ring = |ring: &Vec<Vec<f64>>| -> Vec<DVec2> {
        ring.iter()
            .map(|p| DVec2::new(p.first().copied().unwrap_or(0.0), p.get(1).copied().unwrap_or(0.0)))
            .collect()
    };
    let polygon = |rings: &Vec<Vec<Vec<f64>>>| rings.iter().map(ring).collect();

    Extent {
        bounds: options.bounds,
        mask: options.mask.as_ref().map(|mask| match mask {
            Mask::Polygon(rings) => vec![polygon(rings)],
            Mask::MultiPolygon(polygons) => polygons.iter().map(polygon).collect(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_source_keeps_to_its_bounds_and_its_height() {
        let resolved = |json: &str| {
            let options = TerrainOptions::from_json(json)
                .expect("a relief")
                .expect("one asked for");

            resolve(&options, &Body::EARTH).expect("resolved").source
        };
        let bounded = resolved(r#"{"model":"ign","bounds":[1,44,2,45]}"#);
        let height = resolved(r#"{"height":100}"#);

        assert_eq!(bounded.sources()[0].extent.bounds, Some([1.0, 44.0, 2.0, 45.0]));
        assert!(matches!(height.sources()[0].altitudes, Altitudes::Height(100.0)));
    }

    #[test]
    fn a_height_within_a_box_is_drawn_to_the_finest_level() {
        let max_z = |json: &str| {
            let options = TerrainOptions::from_json(json)
                .expect("a relief")
                .expect("one asked for");

            resolve(&options, &Body::EARTH).expect("resolved").max_z
        };

        assert_eq!(max_z(r#"{"height":100,"bounds":[1,44,1.001,44.001]}"#), MAX_LEVEL);
        assert_eq!(max_z(r#"{"height":100}"#), 0);
    }

    #[test]
    fn a_geotiff_is_a_cog_without_being_told() {
        let options = TerrainOptions {
            source: TerrainSource {
                url: Some("https://e.fr/dem.tif".into()),
                file_grid: Some(0),
                ..TerrainSource::default()
            },
            ..TerrainOptions::default()
        };
        let resolved = resolve(&options, &Body::EARTH).expect("resolved");

        assert!(matches!(
            resolved.source.sources()[0].altitudes,
            Altitudes::File { grid: 0, .. }
        ));
    }
}
