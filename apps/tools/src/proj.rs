//! The reference points of the projections (`tests/fixtures/crs.json`, #497) made again with PROJ and compared: with
//! the file (has PROJ, or the file, changed?) and with isard's projections (`isard_geodesy::projection`: within a
//! millimetre forward and back, 1e-6° of convergence, 1e-7 of scale). The Rust tests and the SDK's `bun test` read
//! the same file.
//!
//! Each CRS's definition from `projinfo EPSG:<code> -o PROJ -q`, its datum shift left out (WGS 84, ETRS89 and RGF93 are
//! taken as one datum), then `proj -f %.6f` for the easting and northing (to the micrometre, easting first whatever
//! the CRS's axes' order) and `proj -V` for the convergence (degrees, to 1e-8) and the scale (to 1e-8).

use crate::Lines;
use glam::DVec2;
use isard_geodesy::projection::{Ellipsoid, Projection};
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// A reference point: where, in which CRS, and what PROJ gives there
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Point {
    pub code: u32,
    pub place: Option<String>,
    pub lon: f64,
    pub lat: f64,
    pub xy: DVec2,
    /// Degrees, the grid's north clockwise from the true north
    pub convergence: f64,
    pub scale: Option<f64>,
}

/// A command's output, given `input`; an error if it fails
pub(crate) fn run(command: &str, args: &[&str], input: &str) -> Result<String, String> {
    let mut child = Command::new(command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{command}: {e} (PROJ's `proj` and `projinfo` on the PATH)"))?;

    child
        .stdin
        .take()
        .ok_or("no stdin")?
        .write_all(input.as_bytes())
        .map_err(|e| e.to_string())?;

    let out = child.wait_with_output().map_err(|e| e.to_string())?;

    if !out.status.success() {
        return Err(format!(
            "{command} {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// PROJ's release (`proj` alone prints it on the error output)
pub(crate) fn version() -> String {
    Command::new("proj")
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .next()
                .map(|l| l.replace("Rel.", "PROJ").trim().to_owned())
        })
        .unwrap_or_else(|| "PROJ".into())
}

/// A CRS's projection as PROJ defines it, without its datum shift (a null one), the terms that only say what kind of
/// definition it is, and its units: every CRS built in is in metres
fn definition(code: u32) -> Result<Vec<String>, String> {
    let text = run("projinfo", &[&format!("EPSG:{code}"), "-o", "PROJ", "-q"], "")?;

    Ok(text
        .split_whitespace()
        .filter(|term| {
            !["+towgs84", "+type", "+no_defs", "+units"]
                .iter()
                .any(|t| term.starts_with(t))
        })
        .map(str::to_owned)
        .collect())
}

/// The bracketed numbers of `proj -V`'s lines starting with `label`, in order
pub(crate) fn verbose_numbers(text: &str, label: &str) -> Vec<f64> {
    text.lines()
        .filter(|line| line.trim_start().starts_with(label))
        .filter_map(|line| {
            let inside = line.split('[').nth(1)?.split(']').next()?;

            inside.trim().parse().ok()
        })
        .collect()
}

/// The first number after `label` on `proj -V`'s lines starting with it (the scales: `Parallel scale (k) : 0.99988505`)
pub(crate) fn verbose_values(text: &str, label: &str) -> Vec<f64> {
    text.lines()
        .filter_map(|line| line.trim_start().strip_prefix(label))
        .filter_map(|rest| {
            rest.trim_start_matches([' ', ':'])
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .collect()
}

/// The points of one CRS computed by PROJ, as `points` places them
fn with_proj(code: u32, points: &[Point], definition: &[String]) -> Result<Vec<Point>, String> {
    let args: Vec<&str> = definition.iter().map(String::as_str).collect();
    let mut input = Lines::default();

    for p in points {
        input.line(&format!("{} {}", p.lon, p.lat));
    }

    let input = input.finish() + "\n";
    let xy: Vec<DVec2> = run("proj", &[&["-f", "%.6f"], args.as_slice()].concat(), &input)?
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse::<f64>);

            Some(DVec2::new(numbers.next()?.ok()?, numbers.next()?.ok()?))
        })
        .collect();
    let verbose = run("proj", &[&["-V"], args.as_slice()].concat(), &input)?;
    let convergences = verbose_numbers(&verbose, "Convergence");
    let scales = verbose_values(&verbose, "Parallel scale (k)");

    if xy.len() != points.len() || convergences.len() != points.len() || scales.len() != points.len() {
        return Err(format!(
            "EPSG:{code}: proj answered for {} points of {}",
            xy.len(),
            points.len()
        ));
    }

    Ok(points
        .iter()
        .enumerate()
        .map(|(i, p)| Point {
            xy: xy[i],
            convergence: convergences[i],
            scale: Some(scales[i]),
            ..p.clone()
        })
        .collect())
}

/// How far isard's projection is from a point: metres forward, metres of the ground back, degrees of convergence,
/// scale; None for a CRS isard does not project
pub(crate) fn deviation(point: &Point) -> Option<[f64; 4]> {
    let projection = Projection::from_epsg(point.code)?;
    let forward = (projection.forward(point.lon, point.lat) - point.xy).length();
    let back = projection.inverse(point.xy);
    // On the sphere of radius a: near enough for a millimetre
    let ground = Ellipsoid::GRS80.a
        * DVec2::new((back.x - point.lon) * point.lat.to_radians().cos(), back.y - point.lat)
            .length()
            .to_radians();
    let (convergence, scale) = projection.convergence_and_scale(point.lon, point.lat);
    let turn = convergence.to_degrees() - point.convergence;

    Some([
        forward,
        ground,
        (turn - 360.0 * (turn / 360.0).round()).abs(),
        point.scale.map_or(0.0, |k| (scale - k).abs()),
    ])
}

/// The tolerances of `deviation`'s four numbers
const TOLERANCES: [f64; 4] = [1e-3, 1e-3, 1e-6, 1e-7];

/// How far isard's projections are from the points at worst, and what of them fails: past a tolerance, or in a CRS
/// isard does not project
fn against_isard(points: &[Point]) -> ([f64; 4], Vec<String>) {
    let mut worst = [0.0f64; 4];
    let mut failures = Vec::new();

    for p in points {
        let place = format!("EPSG:{} at {}, {}", p.code, p.lon, p.lat);
        let Some(d) = deviation(p) else {
            failures.push(format!("{place}: isard does not project this CRS"));

            continue;
        };

        worst = std::array::from_fn(|i| worst[i].max(d[i]));

        // A deviation that is not a number is within no tolerance
        if !d.iter().zip(TOLERANCES).all(|(d, t)| *d < t) {
            failures.push(format!(
                "{place}: {:.4} m forward, {:.4} m back, {:e}° of convergence, {:e} of scale",
                d[0], d[1], d[2], d[3]
            ));
        }
    }

    (worst, failures)
}

/// A fixture's points
pub(crate) fn points(fixture: &Value) -> Result<Vec<Point>, String> {
    fixture["points"]
        .as_array()
        .ok_or("no points")?
        .iter()
        .map(|p| {
            let number = |key: &str| p[key].as_f64().ok_or_else(|| format!("a point without {key}: {p}"));

            Ok(Point {
                code: p["code"]
                    .as_u64()
                    .and_then(|c| u32::try_from(c).ok())
                    .ok_or_else(|| format!("a point without a code: {p}"))?,
                place: p["place"].as_str().map(str::to_owned),
                lon: number("lon")?,
                lat: number("lat")?,
                xy: DVec2::new(number("x")?, number("y")?),
                convergence: number("convergence")?,
                scale: p["scale"].as_f64(),
            })
        })
        .collect()
}

/// A point as the fixture holds it
fn point_json(p: &Point) -> Value {
    let mut object = Map::new();

    object.insert("code".into(), json!(p.code));
    if let Some(place) = &p.place {
        object.insert("place".into(), json!(place));
    }
    object.insert("lon".into(), json!(p.lon));
    object.insert("lat".into(), json!(p.lat));
    object.insert("x".into(), json!(p.xy.x));
    object.insert("y".into(), json!(p.xy.y));
    object.insert("convergence".into(), json!(p.convergence));
    if let Some(scale) = p.scale {
        object.insert("scale".into(), json!(scale));
    }

    Value::Object(object)
}

/// The command: the points made again with PROJ, compared with the file and with isard; the file written again with
/// `write`
pub(crate) fn check(path: &Path, write: bool) -> Result<String, String> {
    let fixture = crate::geojson::read(path)?;
    let points = points(&fixture)?;
    let codes: Vec<u32> = points.iter().fold(Vec::new(), |mut codes, p| {
        if !codes.contains(&p.code) {
            codes.push(p.code);
        }

        codes
    });
    let mut definitions = Map::new();
    let mut computed = std::collections::HashMap::new();

    for &code in &codes {
        let definition = definition(code)?;
        let of_code: Vec<Point> = points.iter().filter(|p| p.code == code).cloned().collect();

        computed.insert(code, with_proj(code, &of_code, &definition)?.into_iter());
        definitions.insert(code.to_string(), json!(definition.join(" ")));
    }

    // In the file's order
    let fresh: Vec<Point> = points
        .iter()
        .filter_map(|p| computed.get_mut(&p.code).and_then(Iterator::next))
        .collect();

    let mut report = Lines::default();
    // Past twice the last digit PROJ prints: 1e-6 m, 1e-8° and 1e-8 of scale
    let changed: Vec<&Point> = points
        .iter()
        .zip(&fresh)
        .filter(|(old, new)| {
            (old.xy - new.xy).length() > 2e-6
                || (old.convergence - new.convergence).abs() > 2e-8
                || old.scale.is_some_and(|k| (k - new.scale.unwrap_or(k)).abs() > 2e-8)
        })
        .map(|(_, new)| new)
        .collect();
    let (worst, failures) = against_isard(&fresh);

    report.line(&format!(
        "{} points of {} CRSs, {}: isard within {:.2e} m forward, {:.2e} m back, {:.2e}° of convergence, \
         {:.2e} of scale",
        fresh.len(),
        codes.len(),
        version(),
        worst[0],
        worst[1],
        worst[2],
        worst[3]
    ));

    if write {
        let file = json!({
            "generator": format!("isard proj-check --write, {}", version()),
            "definitions": definitions,
            "points": fresh.iter().map(point_json).collect::<Vec<_>>(),
        });
        let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;

        std::fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        report.line(&format!("{} written", path.display()));
    } else if !changed.is_empty() {
        report.line(&format!(
            "{} points differ from the file (PROJ changed, or the file): --write writes it again",
            changed.len()
        ));
    }

    if !failures.is_empty() {
        report.line(&format!("isard differs from PROJ:\n  {}", failures.join("\n  ")));

        return Err(report.finish());
    }
    if !write && !changed.is_empty() {
        return Err(report.finish());
    }

    Ok(report.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `proj -V` prints for a point (abridged)
    const VERBOSE: &str = "#Lambert Conformal Conic
Longitude: 2d20'45.96\"E [ 2.3461 ]
Latitude:  48d50'46.32\"N [ 48.8462 ]
Easting (x):   652011.88
Meridian scale (h) : 0.99988505  ( -0.01149 % error )
Parallel scale (k) : 0.99988505  ( -0.01149 % error )
Convergence : -0d28'28.11\" [ -0.47447492 ]
";

    #[test]
    fn proj_verbose_read() {
        assert_eq!(verbose_numbers(VERBOSE, "Convergence"), [-0.474_474_92]);
        assert_eq!(verbose_numbers(VERBOSE, "Longitude"), [2.3461]);
        assert_eq!(verbose_values(VERBOSE, "Parallel scale (k)"), [0.999_885_05]);
    }

    /// Points of the fixture (`tests/fixtures/crs.json`, which the geodesy crate's tests read whole): a conic, a
    /// transverse south of the equator, a polar stereographic its convergence past 90°
    const POINTS: &str = r#"{"points": [
    {"code": 2154, "convergence": -0.47447492, "lat": 48.8462, "lon": 2.3461, "place": "the Panthéon", "scale": 0.99988505, "x": 652011.881683, "y": 6860882.565485},
    {"code": 32740, "convergence": 0.55238771, "lat": -20.8789, "lon": 55.4504, "place": "Saint-Denis of Réunion", "scale": 0.9999211, "x": 338807.609393, "y": 7690477.745333},
    {"code": 3031, "convergence": -166.67, "lat": -77.85, "lon": 166.67, "place": "McMurdo", "scale": 0.9837858, "x": 305467.162732, "y": -1289201.537714}
]}"#;

    #[test]
    fn points_within_their_tolerances() {
        // As the fixture's are read and checked, against isard's projections (PROJ itself only by the command)
        let fixture: Value = serde_json::from_str(POINTS).unwrap();
        let points = points(&fixture).unwrap();

        assert_eq!(points.len(), 3);
        for p in &points {
            let d = deviation(p).unwrap();

            assert!(d.iter().zip(TOLERANCES).all(|(d, t)| *d < t), "EPSG:{} {d:?}", p.code);
        }
        // Written as read
        let again: Vec<Point> = points
            .iter()
            .map(point_json)
            .map(|p| super::points(&json!({ "points": [p] })).unwrap().remove(0))
            .collect();

        assert_eq!(again, points);
    }

    #[test]
    fn a_point_of_a_crs_isard_does_not_project_fails() {
        let fixture: Value = serde_json::from_str(POINTS).unwrap();
        let mut points = points(&fixture).unwrap();

        assert_eq!(against_isard(&points).1, Vec::<String>::new());

        // A CRS not built in (Lambert II étendu), then a point moved by a metre
        points[0].code = 27572;
        points[1].xy.x += 1.0;

        let failures = against_isard(&points).1;

        assert_eq!(failures.len(), 2, "{failures:?}");
        assert!(failures[0].contains("does not project"), "{failures:?}");
    }
}
