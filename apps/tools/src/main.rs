//! isard's command line: data prepared before the map by the computations the map runs (`isard-geodesy`), so that a
//! file prepared once and the same file reprojected on the fly give the same numbers; and parts of isard played on
//! their own, without the map nor a GPU: a file read by the module that owns its format, the tiles a camera chooses,
//! a layer's draw list.
//!
//! ```sh
//! cargo run --release -p isard-tools -- reproject parcels.geojson parcels-wgs84.geojson
//! ```
//!
//! - `reproject`: GeoJSON or a GeoTIFF from one built-in CRS to another (by default its own to longitudes and
//!   latitudes)
//! - `heights`: altitudes to ellipsoidal heights and back by the IGN's geoid grids, in GeoJSON or a GeoTIFF of heights
//! - `attitudes`: a vehicle's panoramas (their positions and attitudes in a projected CRS's grid) to longitudes,
//!   latitudes and attitudes against the true north
//! - `proj-check`: the reference points of the projections (`tests/fixtures/crs.json`) and of the geoid
//!   (`tests/fixtures/geoid.json`) made again with PROJ and compared
//! - `splat-tiles`: a file of Gaussian splats cut into 3D Tiles with levels of detail, which `isard-layers`'
//!   `city::tiles3d` reads
//! - `inspect`: a file read by the module of `isard-layers` that owns its format, found by its first bytes (`lidar` for
//!   LAS, LAZ and COPC, `fields` for GRIB2 and NetCDF, `city::tiles3d` for tiles), and what it understands of it
//! - `tiles`: the tiles a camera chooses (`isard-map`'s camera, the tiles
//!   `isard_map::ground::tiles::GroundTiles` streams), on the plane or the globe
//! - `assets`: the files isard loads from third-party hosts by default (web-ifc, fonts, styles and sprites) gathered
//!   into a folder for a closed network
//! - `draws`: a scene's layers prepared without a GPU (`isard-layers`), their draw lists and the frame's passes as a
//!   backend gets them

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
mod assets;
mod draws;
mod geoid_check;
mod geojson;
mod inspect;
mod panoramas;
mod proj;
mod raster;
mod splat_tiles;
mod tiles;
mod warp;

use isard_geodesy::crs::{Crs, epsg_code};
use isard_geodesy::file_crs;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "isard: data prepared before the map, by the computations the map runs

usage:
  isard reproject <in> <out> [--from <crs>] [--to <crs>] [--resolution <units>] [--nearest]
      GeoJSON (.geojson, .json) or a GeoTIFF (.tif, .tiff) from its CRS (its `crs` member, its GeoKeys; else --from)
      to --to (default EPSG:4326). A GeoTIFF is resampled bilinearly, coarser pixels averaging the source's
      under them (--nearest: the nearest pixel, for classes), its pixels --resolution of the target's units across
      (default: as many pixels along its diagonal as the source)
  isard heights <in> <out> --to ellipsoidal|altitude [--crs <crs>]
      Altitudes (NGF-IGN69 and the overseas networks) to heights above the ellipsoid, or back, by the IGN's geoid
      grids: a GeoJSON's third coordinates, or a GeoTIFF's heights; out of the grids, corrected
      in part up to 4° from them, then unchanged; the report counts these
  isard attitudes <in> <out> [--crs <crs>] [--geoid on|off]
      A vehicle's panoramas (GeoJSON points, `heading`, `pitch`, `roll` in the CRS's grid) to longitudes and
      latitudes, their attitudes turned to the true north by the meridians' convergence; their altitudes raised to
      ellipsoidal heights by the geoid (default on in Lambert-93, as the map does)
  isard proj-check [--fixture <file>] [--geoid-fixture <file>] [--write]
      The reference points of the projections (tests/fixtures/crs.json) and of the geoid (tests/fixtures/geoid.json)
      made again with PROJ (`projinfo`, `proj`, `cct` on the PATH, its grids in its data), compared with the files and
      with isard; --write writes the files again
  isard splat-tiles <scene.sog> <out/> --position <lon,lat,height> [--heading <deg>] [--scale <m>] [--up y|-y|z]
      [--leaf <n>]
      A file of Gaussian splats (SOG) cut into 3D Tiles 1.1 with levels of detail, each tile a glb of
      KHR_gaussian_splatting in SPZ, the scene placed at --position, turned by --heading, scaled by --scale (default
      1), its up axis --up (default y); a node of more than --leaf splats (default 65536) holds a level of detail.
      The color of each splat is kept, not its change with the direction it is seen from
  isard assets <folder> --base <url> [--only ifc,fonts,styles] [--last-code <n>]
      The files isard loads from third-party hosts by default gathered into <folder>, for a closed network where it
      is served at --base: web-ifc, the labels' fonts, the known vector styles with their sprites and fonts, the
      styles rewritten to take them from the folder (their sources left as they are); --only a part of them,
      --last-code the fonts' last character (0x24f: Latin only; default the first 65,536 characters). Prints what to
      give the map

Parts of isard on their own, without the map nor a GPU:
  isard inspect <file> [--page <file>] [--chunk <file>]
      A file read by the module of isard-layers that owns its format, found by its first bytes: LAS, LAZ and COPC
      (lidar: the header, the CRS, the octree, points decoded), GRIB2 and classic NetCDF (fields: each grid), a 3D
      tile's glb, b3dm, i3dm, pnts or cmpt (city::tiles3d: meshes, points, images, features). A COPC file's head alone
      takes its hierarchy page (--page) and a chunk of it (--chunk) apart
  isard tiles [--center <lon,lat>] [--zoom <z>] [--pitch <deg>] [--bearing <deg>] [--size <w>x<h>] [--globe]
      The tiles the camera chooses (isard-map's ground, streamed): how many at each level, the most wanted first,
      on the globe its blend with the plane (defaults: Paris, zoom 15, straight down, 1920x1080)
  isard draws [--center <lon,lat>] [--zoom <z>] [--pitch <deg>] [--bearing <deg>] [--size <w>x<h>] [--blocks <n>]
      A grid of --blocks × --blocks buildings (default 3) and circles prepared by isard-layers for the
      camera's frame (defaults: Paris, zoom 17, pitch 55): their draw lists, the frame's passes walked from its graph,
      the GPU's objects they name: what a renderer draws from

CRSs: EPSG:4326, EPSG:3857, Lambert-93 (EPSG:2154), CC42 to CC50 (3942 to 3950), the UTM zones (326xx, 327xx,
258xx), the overseas grids (5490, 2972, 2975, 4471, 4467), the polar grids (3413, 3995, 3031, 32661, 32761)";

/// A text written line by line: what a command prints, or the input of a program it runs
#[derive(Default)]
pub(crate) struct Lines(String);

impl Lines {
    pub fn line(&mut self, line: &str) {
        self.0.push_str(line);
        self.0.push('\n');
    }

    /// Its text, without the last line's end
    pub fn finish(self) -> String {
        self.0.trim_end().to_owned()
    }
}

/// A command's words: its positional arguments and its options (`--name value` or `--name=value`, `--flag`)
pub(crate) struct Args {
    positional: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

/// The options that take no value
const FLAGS: [&str; 3] = ["--globe", "--nearest", "--write"];

impl Args {
    fn parse(words: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = Self {
            positional: Vec::new(),
            options: Vec::new(),
        };
        let mut words = words.peekable();

        while let Some(word) = words.next() {
            if word.starts_with("--")
                && let Some((name, value)) = word.split_once('=')
            {
                if FLAGS.contains(&name) {
                    return Err(format!("{name} takes no value"));
                }
                args.options.push((name.to_owned(), Some(value.to_owned())));
            } else if !word.starts_with("--") {
                args.positional.push(word);
            } else if FLAGS.contains(&word.as_str()) {
                args.options.push((word, None));
            } else {
                let value = words.next().ok_or_else(|| format!("{word} takes a value"))?;

                args.options.push((word, Some(value)));
            }
        }

        Ok(args)
    }

    /// The value of an option, if given
    fn option(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    /// Whether a flag is given
    fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    /// The input and output paths
    fn paths(&self) -> Result<(&Path, &Path), String> {
        match self.positional.as_slice() {
            [input, output] => Ok((Path::new(input), Path::new(output))),
            _ => Err("expected an input file and an output file".into()),
        }
    }

    /// A CRS option, if given
    fn crs(&self, name: &str) -> Result<Option<Named>, String> {
        self.option(name).map(Named::parse).transpose()
    }

    /// The first option given that is not in `known`
    fn unknown(&self, known: &[&str]) -> Option<&str> {
        self.options
            .iter()
            .map(|(n, _)| n.as_str())
            .find(|n| !known.contains(n))
    }
}

/// A built-in CRS and its EPSG code
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Named {
    pub code: u32,
    pub crs: Crs,
}

impl Named {
    /// Of a name (`EPSG:2154`, `urn:ogc:def:crs:EPSG::2154`, `CRS:84`…)
    pub fn parse(name: &str) -> Result<Self, String> {
        let unknown = || format!("{name}: not a CRS built in (EPSG codes: see `isard help`)");
        let code = epsg_code(name).ok_or_else(unknown)?;
        let crs = Crs::from_epsg(code).ok_or_else(unknown)?;

        Ok(Self { code, crs })
    }

    /// Of an EPSG code
    pub fn epsg(code: u32) -> Result<Self, String> {
        Self::parse(&format!("EPSG:{code}"))
    }

    /// Longitudes and latitudes
    pub const WGS84: Self = Self {
        code: 4326,
        crs: Crs::Geographic,
    };
}

/// Where altitudes go
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Heights {
    /// Altitudes to heights above the ellipsoid: plus the geoid's height
    Ellipsoidal,
    /// Heights above the ellipsoid to altitudes: less it
    Altitude,
}

impl Heights {
    /// The height `z` in the other system at a longitude and latitude (degrees)
    pub fn convert(self, lon: f64, lat: f64, z: f64) -> f64 {
        let n = isard_geodesy::geoid::height(lon, lat);

        match self {
            Self::Ellipsoidal => z + n,
            Self::Altitude => z - n,
        }
    }
}

/// Whether a path is a GeoTIFF's (by its extension)
fn is_tiff(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
}

fn reproject(args: &Args) -> Result<String, String> {
    let (input, output) = args.paths()?;
    let from = args.crs("--from")?;
    let to = args.crs("--to")?.unwrap_or(Named::WGS84);

    if is_tiff(input) {
        let raster = raster::Raster::read(input, "--from", from)?;
        let resolution = args
            .option("--resolution")
            .map(|r| r.parse::<f64>().map_err(|_| format!("--resolution {r}: not a number")))
            .transpose()?;
        let warped = warp::reproject(&raster, to, resolution, args.flag("--nearest"))?;

        warped.write(output)?;

        return Ok(format!(
            "{} × {} pixels in EPSG:{} to {} × {} in EPSG:{}",
            raster.width, raster.height, raster.georef.crs.code, warped.width, warped.height, to.code
        ));
    }

    let mut data = geojson::read(input)?;
    let from = match from {
        Some(from) => from,
        None => geojson::crs_of(&data)?.ok_or("no `crs` member: --from names the CRS of the coordinates")?,
    };
    let count = geojson::reproject(&mut data, from, to)?;

    geojson::write(output, &data)?;

    Ok(format!("{count} positions from EPSG:{} to EPSG:{}", from.code, to.code))
}

fn heights(args: &Args) -> Result<String, String> {
    let (input, output) = args.paths()?;
    let heights = match args.option("--to") {
        Some("ellipsoidal") => Heights::Ellipsoidal,
        Some("altitude") => Heights::Altitude,
        _ => return Err("--to ellipsoidal or --to altitude".into()),
    };

    if is_tiff(input) {
        let mut raster = raster::Raster::read(input, "--crs", args.crs("--crs")?)?;

        let outside = warp::heights(&mut raster, heights)?;

        raster.write(output)?;

        return Ok(format!(
            "{} × {} heights{}",
            raster.width,
            raster.height,
            outside_the_grids(outside)
        ));
    }

    let mut data = geojson::read(input)?;
    let crs = match args.crs("--crs")? {
        Some(crs) => crs,
        None => geojson::crs_of(&data)?.unwrap_or(Named::WGS84),
    };
    let (count, outside) = geojson::heights(&mut data, crs, heights);

    geojson::write(output, &data)?;

    Ok(format!("{count} heights{}", outside_the_grids(outside)))
}

/// What the report of `heights` says of those `count` outside the geoid's grids: nothing without any
fn outside_the_grids(count: usize) -> String {
    if count == 0 {
        return String::new();
    }

    format!(
        ", {count} of them outside the geoid's grids: not to be used (corrected in part near a grid, else unchanged)"
    )
}

fn attitudes(args: &Args) -> Result<String, String> {
    let (input, output) = args.paths()?;
    let mut data = geojson::read(input)?;
    let crs = match args.crs("--crs")? {
        Some(crs) => crs,
        // As the map reads them: the `crs` member, else Lambert-93
        None => geojson::crs_of(&data)?.unwrap_or(Named::epsg(2154)?),
    };
    let geoid = match args.option("--geoid") {
        None => file_crs::geoid_by_default(Some(crs.code), None),
        Some("on") => true,
        Some("off") => false,
        Some(other) => return Err(format!("--geoid {other}: on or off")),
    };
    let count = panoramas::true_north(&mut data, crs, geoid)?;

    geojson::write(output, &data)?;

    Ok(format!(
        "{count} panoramas from EPSG:{} to longitudes and latitudes",
        crs.code
    ))
}

/// The reference points made again with PROJ: the projections' and the geoid's reports, an error if one of them fails
fn proj_check(args: &Args) -> Result<String, String> {
    let projections = proj::check(
        Path::new(args.option("--fixture").unwrap_or("tests/fixtures/crs.json")),
        args.flag("--write"),
    );
    let geoid = geoid_check::check(
        Path::new(args.option("--geoid-fixture").unwrap_or("tests/fixtures/geoid.json")),
        args.flag("--write"),
    );

    match (projections, geoid) {
        (Ok(a), Ok(b)) => Ok(format!("{a}\n{b}")),
        (Err(a), Ok(b) | Err(b)) | (Ok(a), Err(b)) => Err(format!("{a}\n{b}")),
    }
}

fn run(command: &str, args: &Args) -> Result<String, String> {
    let unknown = || format!("{command}: no such command\n\n{USAGE}");
    let known: &[&str] = match command {
        "reproject" => &["--from", "--to", "--resolution", "--nearest"],
        "heights" => &["--to", "--crs"],
        "attitudes" => &["--crs", "--geoid"],
        "proj-check" => &["--fixture", "--geoid-fixture", "--write"],
        "splat-tiles" => &["--position", "--heading", "--scale", "--up", "--leaf"],
        "assets" => &["--base", "--only", "--last-code"],
        "inspect" => &["--page", "--chunk"],
        "draws" => &["--center", "--zoom", "--pitch", "--bearing", "--size", "--blocks"],
        "tiles" => &["--center", "--zoom", "--pitch", "--bearing", "--size", "--globe"],
        _ => return Err(unknown()),
    };

    if let Some(option) = args.unknown(known) {
        return Err(format!("{command}: no option {option}"));
    }

    match command {
        "reproject" => reproject(args),
        "heights" => heights(args),
        "attitudes" => attitudes(args),
        "splat-tiles" => splat_tiles::run(args),
        #[cfg(not(target_arch = "wasm32"))]
        "assets" => assets::run(args),
        "inspect" => inspect::run(args),
        "draws" => draws::run(args),
        "tiles" => tiles::run(args),
        "proj-check" => proj_check(args),
        // `assets` in a wasm32 build, which has no network
        _ => Err(unknown()),
    }
}

fn main() -> ExitCode {
    let is_help = |word: &String| matches!(word.as_str(), "help" | "-h" | "--help");
    let words: Vec<String> = std::env::args().skip(1).collect();
    // `isard`, `isard help` and `isard <command> --help` all print the usage
    let Some(command) = words.first().filter(|command| !is_help(command)).cloned() else {
        println!("{USAGE}");

        return ExitCode::SUCCESS;
    };
    if words[1..].iter().any(|word| word == "-h" || word == "--help") {
        println!("{USAGE}");

        return ExitCode::SUCCESS;
    }
    let result = Args::parse(words.into_iter().skip(1)).and_then(|args| run(&command, &args));

    match result {
        Ok(report) => {
            println!("{report}");

            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("isard {command}: {error}");

            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn args(words: &[&str]) -> Args {
        Args::parse(words.iter().map(|w| (*w).to_owned())).unwrap()
    }

    #[test]
    fn options_and_paths() {
        let a = args(&["in.tif", "--to", "EPSG:2154", "out.tif", "--nearest"]);
        let (input, output) = a.paths().unwrap();

        assert_eq!((input, output), (Path::new("in.tif"), Path::new("out.tif")));
        assert_eq!(a.crs("--to").unwrap().map(|c| c.code), Some(2154));
        assert!(a.flag("--nearest") && !a.flag("--write"));
        assert_eq!(a.unknown(&["--to", "--nearest"]), None);
        assert_eq!(a.unknown(&["--to"]), Some("--nearest"));
        assert!(Args::parse(["--to".to_owned()].into_iter()).is_err());
        // `--write=false` would write
        assert!(Args::parse(["--write=false".to_owned()].into_iter()).is_err());
        assert!(a.crs("--from").unwrap().is_none());
        assert!(args(&["--to", "EPSG:27572"]).crs("--to").is_err());
    }

    #[test]
    fn heights_both_ways() {
        // Paris: the geoid some 44 m above the ellipsoid
        let h = Heights::Ellipsoidal.convert(2.35, 48.85, 35.0);

        assert!((h - 35.0 - 44.6).abs() < 1.0, "{h}");
        assert!((Heights::Altitude.convert(2.35, 48.85, h) - 35.0).abs() < 1e-12);
        // Out of the grids, unchanged
        assert!((Heights::Ellipsoidal.convert(-100.0, 40.0, 35.0) - 35.0).abs() < 1e-12);
    }

    #[test]
    fn commands_say_what_they_take() {
        assert!(run("warp", &args(&[])).unwrap_err().contains("no such command"));
        assert!(
            run("heights", &args(&["--crs", "EPSG:2154", "--bogus", "1"]))
                .unwrap_err()
                .contains("--bogus")
        );
        assert!(
            run("heights", &args(&["a.json", "b.json"]))
                .unwrap_err()
                .contains("--to")
        );
    }
}
