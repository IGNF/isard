//! `isard tiles`: the tiles a camera chooses, without a GPU. The camera of `isard-map` (`camera::Camera`) set
//! as the page sets it, its frame's view made (`Camera::view`), then the visible tiles selected by the former walk of
//! the quadtree at 362 pixels, levels 0 to 20 (`select_lifted`: the tiles the ground drawn alone has in a fresh view,
//! `isard_layers::xyz::ground`, which streams them; it keeps the loading priority and the foveated cone this reports):
//! the count at each level, the first tiles by loading priority, and on the globe its blend with the plane.
//!
//!   isard tiles --center 2.35,48.85 --zoom 15 --pitch 60 --bearing 30 [--size 1920x1080] [--globe]

use crate::Args;
use isard_core::view::tiles::{Previous, Selected, select_lifted};
use isard_geodesy::crs::lon_lat;
use isard_map::camera::tiles::ReliefTops;
use isard_map::camera::{Camera, GLOBE_FULL, GLOBE_NONE, View};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Tiles listed by priority after the counts
const LISTED: usize = 8;

/// A number option, its default if not given
fn number(args: &Args, name: &str, default: f64) -> Result<f64, String> {
    args.option(name)
        .map_or(Ok(default), str::parse)
        .map_err(|_| format!("{name}: a number"))
}

/// The camera of the options `--center <lon,lat>`, `--zoom`, `--pitch`, `--bearing`, `--size <w>x<h>` and `--globe`
/// (defaults: Paris, the zoom and pitch of `defaults`, north up, 1920 × 1080 CSS pixels, Web Mercator's plane), set as
/// the page sets it (`Camera::set_view`: within its limits)
pub(crate) fn camera(args: &Args, (zoom, pitch): (f64, f64)) -> Result<Camera, String> {
    let center: Vec<f64> = args
        .option("--center")
        .unwrap_or("2.35,48.85")
        .split(',')
        .map(|v| v.parse().map_err(|_| "--center lon,lat: numbers".to_owned()))
        .collect::<Result<_, _>>()?;
    let [lon, lat] = center[..] else {
        return Err("--center lon,lat".into());
    };
    let (width, height) = args
        .option("--size")
        .unwrap_or("1920x1080")
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?)))
        .filter(|&(w, h)| w >= 1.0 && h >= 1.0)
        .ok_or("--size <width>x<height>: CSS pixels")?;
    let mut camera = Camera::new(lon, lat, 0.0);

    camera.width = width;
    camera.height = height;
    camera.globe = args.flag("--globe");
    camera.set_view(
        lon,
        lat,
        number(args, "--zoom", zoom)?,
        number(args, "--pitch", pitch)?,
        number(args, "--bearing", 0.0)?,
    );

    Ok(camera)
}

/// The tiles the ground of `view` draws, as the scene's ground selects them: no relief, no previous selection
pub(crate) fn select(view: &View) -> Vec<Selected> {
    select_lifted(
        view,
        (0, isard_layers::xyz::ground::GROUND_MAX_LEVEL),
        isard_layers::xyz::source::RASTER_PIXELS,
        f64::INFINITY,
        (&ReliefTops::default(), &Previous::default()),
    )
}

/// The report of `isard tiles`
pub(crate) fn run(args: &Args) -> Result<String, String> {
    if let Some(extra) = args.positional.first() {
        return Err(format!("{extra}: takes no file"));
    }

    let camera = camera(args, (15.0, 0.0))?;
    let view = camera.view();
    let selected = select(&view);
    let mut levels = BTreeMap::<u8, usize>::new();
    let mut out = String::new();

    for s in &selected {
        *levels.entry(s.tile.z).or_default() += 1;
    }

    let center = lon_lat(camera.center);

    let _ = writeln!(
        out,
        "camera (isard_map::camera::Camera): {:.4}, {:.4}, zoom {:.2}, pitch {:.1}°, bearing \
         {:.1}°, {} × {} CSS pixels, {}",
        center.x,
        center.y,
        camera.zoom,
        camera.pitch,
        camera.bearing,
        camera.width,
        camera.height,
        if camera.globe { "globe" } else { "Web Mercator" }
    );
    if camera.globe {
        let factor = view.globe.factor;
        let what = if factor >= 1.0 {
            "the sphere"
        } else if factor <= 0.0 {
            "the plane"
        } else {
            "between the sphere and the plane"
        };

        let _ = writeln!(
            out,
            "globe: blend {factor:.2} ({what}: the sphere up to zoom {GLOBE_FULL}, the plane from {GLOBE_NONE}, put off \
             under a tilt)"
        );
    }
    let _ = writeln!(
        out,
        "{} tiles (the former walk of the quadtree, `select_lifted`), {} in the foveated cone",
        selected.len(),
        selected.iter().filter(|s| s.central).count()
    );
    for (z, count) in &levels {
        let _ = writeln!(out, "  z{z:<2} {count:>4}");
    }
    let _ = writeln!(
        out,
        "first by priority (distance, raised away from the screen's center):"
    );
    for s in selected.iter().take(LISTED) {
        let _ = writeln!(
            out,
            "  {}/{}/{}  priority {:.0}{}",
            s.tile.z,
            s.tile.x,
            s.tile.y,
            s.priority,
            if s.central { "  central" } else { "" }
        );
    }

    Ok(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Args {
        Args::parse(words.iter().map(|w| (*w).to_owned())).unwrap()
    }

    #[test]
    fn a_tilted_camera_takes_tiles_of_several_levels() {
        let report = run(&args(&["--center", "2.35,48.85", "--zoom", "15", "--pitch", "60"])).unwrap();
        let levels = report.lines().filter(|l| l.starts_with("  z")).count();

        assert!(levels >= 3, "{report}");
        // The tile under the camera first, at level 16 (Notre-Dame and the Île de la Cité)
        assert!(report.contains("  16/33195/22548  priority"), "{report}");
    }

    #[test]
    fn the_globe_blends_into_the_plane() {
        let blend = |zoom: &str| {
            let camera = camera(&args(&["--zoom", zoom, "--globe"]), (15.0, 0.0)).unwrap();

            camera.view().globe.factor
        };

        assert!((blend("3") - 1.0).abs() < 1e-12);
        assert!((blend("6") - 0.5).abs() < 1e-9);
        assert!(blend("9").abs() < 1e-12);
    }

    #[test]
    fn options_are_checked() {
        assert!(camera(&args(&["--center", "2.35"]), (15.0, 0.0)).is_err());
        assert!(camera(&args(&["--size", "1920"]), (15.0, 0.0)).is_err());
        assert!(camera(&args(&["--zoom", "high"]), (15.0, 0.0)).is_err());
        assert!(run(&args(&["file.json"])).is_err());
    }
}
