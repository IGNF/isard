//! The application: its options, then its map in a window (`event_loop`) or drawn once without one (`--screenshot`), on
//! either backend (`backend`)

#[cfg(test)]
#[path = "../tests/scenes/adapter.rs"]
mod adapter;
pub mod backend;
#[cfg(test)]
#[path = "../tests/scenes/comparison.rs"]
mod comparison;
mod controls;
mod event_loop;
mod imagery;
mod map;
mod military;
mod models;
pub mod native_map;
pub mod network;
pub mod open;
mod opening;
mod picking;
mod placed;
mod profile;
#[cfg(target_os = "ios")]
mod scene;
mod tactical;
pub mod vectors;
#[cfg(target_vendor = "apple")]
mod window;

use backend::NativeBackend;
use isard_system::native::local::run_tasks;
use map::{Basemap, View};
use native_map::NativeMap;
use network::Wake;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The window's size by default (CSS pixels), that of `bun run profile`'s page
const SIZE: (f64, f64) = (1280.0, 800.0);
/// Milliseconds the map loads before a profile's moves (`bun run profile`'s wait)
const PROFILE_WAIT_MS: f64 = 15_000.0;
/// A flight's frames (`--fly`: three seconds at 60 frames a second)
const FLIGHT_FRAMES: u32 = 180;
/// The flight's reach (degrees of longitude), times the sine of an angle that grows from 0 to 1 radian: it goes 5° east
/// (6 × sin 1), a little slower at the end. Kept so: the times measured after it stay comparable
const FLIGHT_DEGREES: f64 = 6.0;
/// A screenshot's frames with nothing loading, and how long it may load
const SCREENSHOT_QUIET: u32 = 30;
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(120);

const HELP: &str = "isard-native: the map drawn natively (Metal, Vulkan or DirectX 12 through wgpu, or Metal without it)

Usage: isard-native [options]

  --basemap ortho|plan|plan-lambert93   the Géoplateforme's orthophotos (default), PLAN IGN, or PLAN IGN in
                           Lambert-93 reprojected
  --center LON,LAT         where the camera looks (default 5.7245,45.1850: Grenoble)
  --zoom Z --pitch P --bearing B   (default 14.8, 70, -20)
  --night                  the night (N toggles it)
  --size WxH               the window's size, CSS pixels (default 1280x800)
  --pixel-ratio R          device pixels per CSS pixel (default: the screen's)
  --no-antialias           one sample a pixel, as the page's `antialias: false`
  --no-cache               every request to the network (the cache: the platform's cache folder, isard-native)
  --profile[=WAIT_S]       once loaded (15 s by default), the moves of `bun run profile`, their frame times
                           printed, then quits
  --screenshot PATH        no window: the map drawn headless once loaded, written to PATH as a PNG
  --pick X,Y               with --screenshot: what is at this point (CSS pixels) once loaded, printed
  --fly                    with --screenshot: a fast flight across France first, then how long until it
                           has all loaded (the network's and the uploads' pace)
  --backend wgpu|metal     drawn through wgpu (default) or on Metal without it (macOS)
  --tiles3d URL|PATH       a 3D Tiles layer over the map (a tileset.json; again for more), on either backend
  --nitf URL|PATH          a NITF file's images over the basemap, each placed by its corners (again for more),
                           on either backend
  --pointcloud URL|PATH    a point cloud over the map (a COPC file, an EPT's ept.json, a Potree's metadata.json or
                           cloud.js; again for more), its CRS the one its file names, on either backend
  --wind PATH              the wind of a GRIB2 or classic NetCDF file (a model's east and north components) as
                           particles over the map, at its first hour, on either backend
  --street-wind U,V        the wind through the streets around the view for a wind far away of U m/s towards the east
                           and V towards the north, between OpenFreeMap's buildings, on either backend
  --model URL|PATH         a model (glTF binary .glb, or COLLADA .dae) standing at the view's center on the relief
                           (again for more), on either backend
  --projected-image JSON   a photo thrown onto the scene from the camera that took it, map.addProjectedImage's options
                           ({\"image\": URL or path, \"camera\": {...}, \"opacity\": 0.8}; again for more), on either backend
  --panoramas JSON         360° photos as panoramas, map.addPanoramas' options ({\"photos\": [{\"url\", \"lonLat\",
                           \"heading\"}], \"backgroundDistance\"}), the first shown, on either backend
  --video JSON             a video in the scene, map.addVideo's options ({\"video\": URL or path, \"klv\": URL or path}
                           for a drone's video thrown from its metadata's cameras, or with a \"camera\" or \"corners\";
                           again for more), playing on the map's clock and looping, its first frame in a
                           screenshot, on either backend (macOS)
  --military JSON          points drawn as their military symbols, addMilitarySymbols' options ({\"data\": a
                           GeoJSON feature collection or a file's path, \"sidc\": [\"get\", \"sidc\"], \"symbol\":
                           {\"uniqueDesignation\": [\"get\", \"name\"]}, \"size\": 28}; again for more), isard's own
                           symbols, on either backend
  --tactical JSON          a plan's tactical graphics, addTacticalGraphics' options with the graphics the page gives
                           tacticalGraphic ({\"graphics\": [{\"sidc\", \"points\": [[lon, lat], …], \"options\":
                           {\"name\", \"width\"}}] or a file's path, \"width\": 2.5, \"fillOpacity\": 0.35,
                           \"textSize\": 13}; again for more), on either backend
  --trees --lamps --furniture   the trees, the street lamps, the street furniture placed in the basemap's tiles
                           around the view, as the SDK's `trees()`, `lamps()`, `furniture()`, on either backend

Drag to pan, right-drag (or Ctrl or Shift and drag) to turn and tilt, scroll or pinch to zoom, double-click to zoom in
(out with Shift), rotate two fingers to turn; the arrows pan, Shift and the arrows turn and tilt; N toggles
the night; Escape quits.";

/// What draws the map
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawing {
    /// wgpu (Metal, Vulkan or DirectX 12)
    Wgpu,
    /// Metal without wgpu (Apple's systems; the only one on iOS)
    Metal,
}

/// What the command line asks for
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag an option of the command line, each on its own"
)]
struct Options {
    view: View,
    basemap: Basemap,
    night: bool,
    size: (f64, f64),
    pixel_ratio: Option<f64>,
    /// The frame multisampled (the page's `antialias` option)
    antialias: bool,
    cache: bool,
    profile: Option<f64>,
    screenshot: Option<String>,
    /// What draws the map (`--backend`)
    backend: Drawing,
    /// With `--screenshot`: what is at this point (CSS pixels) once loaded, printed (`--pick`)
    pick: Option<(f64, f64)>,
    /// With `--screenshot`: a fast flight first, then the time until it has loaded (`--fly`)
    fly: bool,
    /// 3D Tiles layers over the map, by their tilesets' URLs (`--tiles3d`)
    tiles3d: Vec<String>,
    /// NITF files, by their URLs (`--nitf`, a path made a `file://` URL): each image a raster layer over the basemap
    nitf: Vec<String>,
    /// Point clouds over the map, by their files' URLs (`--pointcloud`)
    point_clouds: Vec<String>,
    /// Things placed in the basemap's tiles around the view (`--trees`, `--lamps`, `--furniture`)
    placed: Vec<placed::Things>,
    /// The wind of a model's file over the map (`--wind`)
    wind: Option<String>,
    /// The wind through the streets for a wind far away towards the east and the north, m/s (`--street-wind`)
    street_wind: Option<[f64; 2]>,
    /// Model layers, by their files' URLs (`--model`, a path made a `file://` URL)
    models: Vec<String>,
    /// Photos thrown onto the scene, `map.addProjectedImage`'s options as JSON (`--projected-image`)
    projected_images: Vec<String>,
    /// 360° photos as panoramas, `map.addPanoramas`' options as JSON (`--panoramas`)
    panoramas: Option<String>,
    /// Videos in the scene, `map.addVideo`'s options as JSON (`--video`)
    videos: Vec<String>,
    /// Military symbols, `addMilitarySymbols`' options as JSON (`--military`)
    military: Vec<String>,
    /// Tactical graphics, `addTacticalGraphics`' options and the graphics as JSON (`--tactical`)
    tactical: Vec<String>,
}

impl Options {
    #[expect(clippy::too_many_lines, reason = "one arm per option, read in turn")]
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            view: View::default(),
            basemap: Basemap::Ortho,
            night: false,
            size: SIZE,
            pixel_ratio: None,
            antialias: true,
            cache: true,
            profile: None,
            screenshot: None,
            backend: Drawing::Wgpu,
            pick: None,
            fly: false,
            tiles3d: Vec::new(),
            nitf: Vec::new(),
            point_clouds: Vec::new(),
            placed: Vec::new(),
            wind: None,
            street_wind: None,
            models: Vec::new(),
            projected_images: Vec::new(),
            panoramas: None,
            videos: Vec::new(),
            military: Vec::new(),
            tactical: Vec::new(),
        };
        let number = |value: Option<String>, name: &str| {
            value
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .ok_or(format!("{name}: a number"))
        };
        let positive = |value: Option<String>, name: &str| {
            number(value, name).and_then(|v| if v > 0.0 { Ok(v) } else { Err(format!("{name}: over 0")) })
        };

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--basemap" => {
                    options.basemap = match args.next().as_deref() {
                        Some("ortho") => Basemap::Ortho,
                        Some("plan") => Basemap::Plan,
                        Some("plan-lambert93") => Basemap::PlanLambert93,
                        _ => return Err("--basemap: ortho, plan or plan-lambert93".into()),
                    };
                }
                "--center" => {
                    let value = args.next().unwrap_or_default();
                    let (lon, lat) = value.split_once(',').ok_or("--center: LON,LAT")?;

                    options.view.center = [
                        number(Some(lon.to_owned()), "--center")?,
                        number(Some(lat.to_owned()), "--center")?,
                    ];
                }
                "--zoom" => options.view.zoom = number(args.next(), "--zoom")?,
                "--pitch" => options.view.pitch = number(args.next(), "--pitch")?,
                "--bearing" => options.view.bearing = number(args.next(), "--bearing")?,
                "--night" => options.night = true,
                "--size" => {
                    let value = args.next().unwrap_or_default();
                    let (w, h) = value.split_once('x').ok_or("--size: WxH")?;

                    options.size = (
                        positive(Some(w.to_owned()), "--size")?,
                        positive(Some(h.to_owned()), "--size")?,
                    );
                }
                "--pixel-ratio" => options.pixel_ratio = Some(positive(args.next(), "--pixel-ratio")?),
                "--no-antialias" => options.antialias = false,
                "--no-cache" => options.cache = false,
                "--backend" => match args.next().as_deref() {
                    Some("wgpu") => options.backend = Drawing::Wgpu,
                    Some("metal") if cfg!(target_vendor = "apple") => options.backend = Drawing::Metal,
                    _ => return Err("--backend: wgpu, or metal on Apple's systems".into()),
                },
                "--screenshot" => options.screenshot = Some(args.next().ok_or("--screenshot: a path")?),
                "--pick" => {
                    let value = args.next().unwrap_or_default();
                    let (x, y) = value.split_once(',').ok_or("--pick: X,Y")?;

                    options.pick = Some((
                        number(Some(x.to_owned()), "--pick")?,
                        number(Some(y.to_owned()), "--pick")?,
                    ));
                }
                "--fly" => options.fly = true,
                "--trees" => options.placed.push(placed::Things::Trees),
                "--lamps" => options.placed.push(placed::Things::Lamps),
                "--furniture" => options.placed.push(placed::Things::Furniture),
                "--tiles3d" => options
                    .tiles3d
                    .push(file_url(&args.next().ok_or("--tiles3d: a tileset's URL or path")?)?),
                "--nitf" => options
                    .nitf
                    .push(file_url(&args.next().ok_or("--nitf: a NITF file's URL or path")?)?),
                "--pointcloud" => options.point_clouds.push(file_url(
                    &args.next().ok_or("--pointcloud: a point cloud's URL or path")?,
                )?),
                "--wind" => options.wind = Some(args.next().ok_or("--wind: a GRIB2 or NetCDF file's path")?),
                "--street-wind" => {
                    let value = args.next().unwrap_or_default();
                    let (u, v) = value.split_once(',').ok_or("--street-wind: U,V")?;

                    options.street_wind = Some([
                        number(Some(u.to_owned()), "--street-wind")?,
                        number(Some(v.to_owned()), "--street-wind")?,
                    ]);
                }
                "--model" => options
                    .models
                    .push(file_url(&args.next().ok_or("--model: a model's URL or path")?)?),
                "--projected-image" => options
                    .projected_images
                    .push(args.next().ok_or("--projected-image: its options as JSON")?),
                "--panoramas" => options.panoramas = Some(args.next().ok_or("--panoramas: their options as JSON")?),
                "--video" => options.videos.push(args.next().ok_or("--video: its options as JSON")?),
                "--military" => options
                    .military
                    .push(args.next().ok_or("--military: its options as JSON")?),
                "--tactical" => options
                    .tactical
                    .push(args.next().ok_or("--tactical: its options as JSON")?),
                "--profile" => options.profile = Some(PROFILE_WAIT_MS),
                "--help" | "-h" => return Err(HELP.into()),
                other => match other.strip_prefix("--profile=") {
                    Some(seconds) => options.profile = Some(number(Some(seconds.to_owned()), "--profile")? * 1000.0),
                    None => return Err(format!("{other}: unknown\n\n{HELP}")),
                },
            }
        }

        if options.screenshot.is_none() && (options.pick.is_some() || options.fly) {
            return Err("--pick and --fly: with --screenshot".into());
        }
        if options.screenshot.is_some() && options.profile.is_some() {
            return Err("--profile: in a window, without --screenshot".into());
        }

        Ok(options)
    }
}

/// The URL of a file given by its URL or its path: a URL as it is, a path made a `file://` URL of its absolute path,
/// its `#`, `%` and spaces escaped (`file:///C:/data/a.glb` on Windows)
fn file_url(given: &str) -> Result<String, String> {
    if given.contains("://") {
        return Ok(given.to_owned());
    }

    let path = std::path::absolute(given).map_err(|e| format!("{given}: {e}"))?;
    let path = path.to_str().ok_or_else(|| format!("{given}: a path not in UTF-8"))?;
    let path = if cfg!(windows) {
        format!("/{}", path.replace('\\', "/"))
    } else {
        path.to_owned()
    };
    let escaped: Vec<String> = path.split('/').map(isard_system::url::component).collect();

    Ok(format!("file://{}", escaped.join("/")))
}

/// The path of the file at a `file://` URL (`file_url`'s, or one of a file it names), as a browser reads it: its query
/// and fragment left out, its escapes undone; None for another URL
fn file_path(url: &str) -> Option<String> {
    let path = url.strip_prefix("file://")?.split(['?', '#']).next()?;
    let path = isard_system::url::decoded(path).unwrap_or_else(|| path.to_owned());

    // `/C:/data/a.glb`
    if cfg!(windows) {
        return Some(path.strip_prefix('/').map(str::to_owned).unwrap_or(path));
    }

    Some(path)
}

/// The map of `options` drawn on the backend `B` without a window once loaded, its frame written to `path` as a PNG
/// (`--screenshot`)
fn screenshot<B: NativeBackend>(options: &Options, path: &str) -> Result<(), String> {
    let ratio = options.pixel_ratio.unwrap_or(1.0);
    let size = (
        (options.size.0 * ratio).round() as u32,
        (options.size.1 * ratio).round() as u32,
    );
    let mut map = NativeMap::new(
        B::headless(size, options.antialias)?,
        size,
        ratio,
        std::rc::Rc::new(|| {}),
    );

    map.waits_for_labels = true;
    open::open(&mut map, options, &(Arc::new(|| {}) as Wake))?.finish(&mut map)?;
    if options.fly {
        fly(&mut map)?;
    }

    let started = Instant::now();
    // The end of the last frame with something still loading
    let mut last_loading = started;
    let mut quiet = 0;

    while quiet < SCREENSHOT_QUIET {
        if started.elapsed() > SCREENSHOT_TIMEOUT {
            return Err(format!("still loading after {} s", SCREENSHOT_TIMEOUT.as_secs()));
        }
        run_tasks();
        if map.draw_frame(None)? {
            quiet = 0;
            last_loading = Instant::now();
        } else {
            quiet += 1;
        }
        std::thread::sleep(Duration::from_millis(16));
    }

    if options.fly {
        println!(
            "loaded {:.2} s after the flight",
            last_loading.duration_since(started).as_secs_f64()
        );
    }
    if let Some(at) = options.pick {
        let picked = picking::pick_once(&mut map, at, |map| map.draw_frame(None).map(|_| ()))?;

        println!("picked at {},{}: {picked}", at.0, at.1);
    }

    image::save_buffer(
        path,
        map.read_frame()?.pixels(),
        size.0,
        size.1,
        image::ColorType::Rgba8,
    )
    .map_err(|e| e.to_string())
}

/// A fast flight (`--fly`): the camera east over the view's width at each frame, as a hand flinging the map
fn fly(map: &mut NativeMap<impl NativeBackend>) -> Result<(), String> {
    let camera = map.map_view.layered.map.nav.camera.clone();
    let from = isard_geodesy::crs::lon_lat(camera.center);

    for k in 0..FLIGHT_FRAMES {
        let lon = from.x + FLIGHT_DEGREES * (f64::from(k) / f64::from(FLIGHT_FRAMES)).sin();

        map.map_view
            .layered
            .map
            .nav
            .camera
            .set_view(lon, from.y, camera.zoom, camera.pitch, camera.bearing);
        run_tasks();
        map.draw_frame(None)?;
        // At the GPU's pace, as a screen would
        map.backend.finish()?;
    }

    Ok(())
}

/// Runs the application on the backend `B`: in its window, or for a screenshot
fn run<B: NativeBackend>(options: Options) -> Result<(), String> {
    match options.screenshot.clone() {
        Some(path) => screenshot::<B>(&options, &path),
        None => event_loop::run::<B>(options),
    }
}

/// Runs the application with the command line's arguments
pub fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) if message == HELP => {
            println!("{HELP}");

            return;
        }
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    #[cfg(target_vendor = "apple")]
    let done = if options.backend == Drawing::Metal || cfg!(target_os = "ios") {
        run::<isard_rhi::metal::frame::Metal>(options)
    } else {
        run::<isard_rhi::wgpu::frame::Wgpu>(options)
    };
    #[cfg(not(target_vendor = "apple"))]
    let done = run::<isard_rhi::wgpu::frame::Wgpu>(options);

    if let Err(error) = done {
        eprintln!("isard-native: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|&a| a.to_owned()))
    }

    #[test]
    fn options_read_the_view_and_the_switches() {
        let options = parse(&[
            "--basemap",
            "plan",
            "--center",
            "2.33,48.87",
            "--zoom",
            "16.8",
            "--no-cache",
            "--no-antialias",
        ])
        .expect("valid");

        assert_eq!(options.basemap, Basemap::Plan);
        assert_eq!((options.view.center, options.view.zoom), ([2.33, 48.87], 16.8));
        assert!(!options.cache && !options.antialias && options.profile.is_none());
        assert_eq!(parse(&["--profile=20"]).expect("valid").profile, Some(20_000.0));
        assert_eq!(parse(&["--size", "800x600"]).expect("valid").size, (800.0, 600.0));
    }

    #[test]
    fn a_path_is_a_file_s_url() {
        let options = parse(&[
            "--pointcloud",
            "/data/a.copc.laz",
            "--tiles3d",
            "https://a.fr/tileset.json",
        ])
        .expect("valid");

        assert_eq!(options.point_clouds, ["file:///data/a.copc.laz"]);
        assert_eq!(options.tiles3d, ["https://a.fr/tileset.json"]);
    }

    #[test]
    fn a_path_and_what_its_file_names_are_found_whatever_their_letters() {
        let url = file_url("/data/Lot #3/50 %/tileset.json").expect("a path");

        assert_eq!(file_path(&url).as_deref(), Some("/data/Lot #3/50 %/tileset.json"));

        // As a tileset names its tiles, escaped or not
        for uri in ["a%20b.glb", "a b.glb", "a%20b.glb?v=1"] {
            let child = isard_system::url::resolve(&url, uri);

            assert_eq!(file_path(&child).as_deref(), Some("/data/Lot #3/50 %/a b.glb"), "{uri}");
        }
        assert_eq!(file_path("https://a.fr/a.glb"), None);
    }

    #[test]
    fn options_refuse_what_they_do_not_know() {
        assert!(parse(&["--zoom", "near"]).is_err());
        assert!(parse(&["--basemap", "satellite"]).is_err());
        assert!(parse(&["--center", "2.33"]).is_err());
        assert!(parse(&["--size", "0x600"]).is_err() && parse(&["--pixel-ratio", "-1"]).is_err());
        assert!(parse(&["--fly"]).is_err() && parse(&["--pick", "1,2"]).is_err());
        assert!(parse(&["--screenshot", "a.png", "--profile"]).is_err());
        assert!(parse(&["--screenshot", "a.png", "--pick", "1,2"]).is_ok());
        assert!(parse(&["--frobnicate"]).is_err_and(|e| e.contains(HELP)));
    }
}
