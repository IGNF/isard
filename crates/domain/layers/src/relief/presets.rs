//! A relief's options (`setTerrain`'s: a named model, a URL and its encoding or format, several sources composed)
//! turned into where its altitudes come from (`source::ReliefSource`), its finest level, whether the geoid raises it
//! and its credits. The models isard knows by name: on the Earth the Terrain Tiles of AWS (worldwide, Terrarium PNGs)
//! by default, or the IGN's terrain model (France, raised by the geoid); NASA's on the Moon and Mars.

use super::composed::{Extent, Mode};
use super::dted;
use super::encodings::Encoding;
use super::source::{Altitudes, ReliefSource, Source};
use crate::vector_tiles::known_styles;
use glam::DVec2;
use isard_geodesy::body::Body;
use serde::Deserialize;

/// The IGN terrain model (RGE ALTI and its fill-ins, France), raw altitudes in metres from the Géoplateforme's WMS
pub const IGN_TERRAIN: &str = "https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap\
&LAYERS=ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES&STYLES=&CRS=EPSG:3857&BBOX={bbox}&WIDTH=256&HEIGHT=256\
&FORMAT=image/x-bil;bits=32";
/// The Terrain Tiles of AWS's open data registry, worldwide (SRTM, EU-DEM, GMTED… merged by Mapzen), Terrarium PNGs of
/// 256 px to level 14, altitudes above the mean sea level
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
const BODY_TERRAIN_MAX_LEVEL: u8 = 8;
/// The finest level of a source that says none
const MAX_LEVEL: u8 = 15;

/// The Earth's named terrain models
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Model {
    /// Worldwide: the Terrain Tiles of AWS
    TerrainTiles,
    /// France: the IGN's RGE ALTI, raised by the geoid
    Ign,
}

/// What a URL of altitudes is when its extension does not say
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// A Cloud-Optimized `GeoTIFF`, read by the page's loader (until the reprojection is ported)
    Cog,
    /// A DTED cell
    Dted,
}

/// How tiles encode their altitudes
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TileEncoding {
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

/// A source of relief, alone or one of several composed (the SDK's `TerrainSource`)
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SourceOptions {
    /// One of the Earth's named models
    pub model: Option<Model>,
    /// The index of the page's loader that reads it, among those given with the options: a COG, read by the page
    /// until the reprojection is ported
    pub loader: Option<usize>,
    /// Altitudes of tiles (`{z}`, `{x}`, `{y}` or `{bbox}`), an `ArcGIS` image service, a DTED cell
    pub url: Option<String>,
    /// How the tiles of `url` encode their altitudes
    pub encoding: Option<TileEncoding>,
    /// What `url` is when its extension does not say
    pub format: Option<Format>,
    /// Credits of its altitudes (HTML), else its model's
    pub attribution: Option<String>,
    /// A constant in metres instead of a model
    pub height: Option<f64>,
    /// Finest level of its tiles
    pub max_zoom: Option<u8>,
    /// Where it applies: west, south, east, north (degrees)
    pub bounds: Option<[f64; 4]>,
    /// Where it applies: within a polygon
    pub mask: Option<Mask>,
    /// How it lays its altitudes over those before it (default `Replace`)
    pub mode: Option<Mode>,
}

/// A relief's options (the SDK's `TerrainOptions`, its exaggeration aside): one source, or several composed
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliefOptions {
    #[serde(flatten)]
    /// Its one source
    pub source: SourceOptions,
    /// Several sources composed, in order (its one source left aside)
    pub sources: Vec<SourceOptions>,
    /// Whether its altitudes are raised by the French geoid (default its models')
    pub geoid: Option<bool>,
}

impl ReliefOptions {
    /// Options read from their JSON (the page's `TerrainOptions`)
    ///
    /// # Errors
    ///
    /// The text is not the JSON of a relief's options
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("the relief's options: {e}"))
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
/// A body without a model of its own and no URL, a PNG encoding without a tile template, a COG without the page's loader
pub fn resolve(options: &ReliefOptions, body: &Body) -> Result<Resolved, String> {
    if options.sources.is_empty() {
        let one = resolve_source(&options.source, body)?;
        let source = Source {
            altitudes: one.altitudes,
            max_z: one.max_z,
            extent: Extent::default(),
            mode: Mode::Replace,
        };

        return Ok(Resolved {
            source: ReliefSource::new(vec![source], false, body),
            max_z: options.source.max_zoom.unwrap_or(one.max_z),
            geoid: options.geoid.unwrap_or(one.geoid),
            credits: one.credits.into_iter().collect(),
        });
    }

    let mut sources = Vec::with_capacity(options.sources.len());
    let (mut geoid, mut credits) = (false, Vec::<String>::new());

    for given in &options.sources {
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
            mode: given.mode.unwrap_or(Mode::Replace),
        });
    }

    let finest = sources
        .iter()
        .map(|s| {
            if matches!(s.altitudes, Altitudes::Height(_)) {
                0
            } else {
                s.max_z
            }
        })
        .max()
        .unwrap_or(0);

    Ok(Resolved {
        source: ReliefSource::new(sources, true, body),
        max_z: options.source.max_zoom.unwrap_or(finest),
        geoid: options.geoid.unwrap_or(geoid),
        credits,
    })
}

/// One source from its options, credited as its model is unless it says its own credits
fn resolve_source(options: &SourceOptions, body: &Body) -> Result<Resolution, String> {
    let mut resolution = model(options, body)?;

    if let Some(credits) = &options.attribution {
        resolution.credits = Some(credits.clone());
    }

    Ok(resolution)
}

/// One source from its options: a model by name, else the altitudes of its URL as its format or encoding says
fn model(options: &SourceOptions, body: &Body) -> Result<Resolution, String> {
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
        return Ok(if options.model == Some(Model::Ign) {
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
                    // The sea floor of the model at sea level: the oceans stay flat under the basemap's water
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
    let format = options.format.or_else(|| dted::is_dted(&url).then_some(Format::Dted));

    match format {
        Some(Format::Cog) => Err(format!("a COG relief is read by the page's loader ({url})")),
        // A DTED cell: read whole, its tiles sampled from it
        Some(Format::Dted) => Ok(Resolution {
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
                TileEncoding::Float32 => None,
                TileEncoding::Terrarium => Some(Encoding::Terrarium),
                TileEncoding::Mapbox => Some(Encoding::Mapbox),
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

        encode_component(&serde_json::json!({ "wkt": wkt }).to_string())
    };
    let base = url.strip_suffix('/').unwrap_or(url);

    format!("{base}/exportImage?f=image&format=bsq&pixelType=F32&size=256,256&bboxSR={crs}&imageSR={crs}&bbox={{bbox}}")
}

/// A URL's component escaped as JavaScript's `encodeURIComponent` escapes it
fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Where a composed source applies
fn extent(options: &SourceOptions) -> Extent {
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
