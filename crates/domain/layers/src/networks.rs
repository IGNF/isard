//! Domain · networks — a network the map displays: edges between nodes, colored by a value per node (travel time,
//! water depth…) the application computes; does not compute those values.
//!
//! - here: its edges checked, its costs, width factors and default ramp as uploaded
//! - `style`: how it is drawn
//! - `api`: its class of the public API, declared for wasm-facade
//! - `levels`: its levels of detail
//! - `layer`: the layer itself, its tables on the GPU and its draws each frame

#[cfg(isard_api)]
pub mod api;
pub mod layer;
pub mod levels;
pub mod style;

use glam::DVec2;
use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;

/// Stored for a closed way: Infinity does not survive every driver's float textures (some read it back as 0); the
/// shaders take values and costs from 1e29 up as unreachable
pub const CLOSED: f32 = 1e30;

/// Points in Mercator (interleaved) from their 32-bit offsets round `origin`, as the page hands a network's nodes and
/// lines over: exact to the centimetre across a region, half the bytes
#[must_use]
pub fn points_from(origin: DVec2, offsets: &[f32]) -> Vec<f64> {
    // Filled in place: millions of points for a region
    let mut points = vec![0.0; offsets.len() / 2 * 2];

    for (point, offset) in points.as_chunks_mut::<2>().0.iter_mut().zip(offsets.as_chunks::<2>().0) {
        *point = [origin.x + f64::from(offset[0]), origin.y + f64::from(offset[1])];
    }

    points
}

/// A network's arrays as the page gives them: `numbers` of its nodes, a longitude and a latitude each, and its edges as
/// node index pairs, every node among them
///
/// # Errors
///
/// When a count is odd or an edge names a node past the last
pub fn check(numbers: usize, edges: &[u32]) -> Result<(), String> {
    if !numbers.is_multiple_of(2) {
        return Err(format!("network nodes must be lon, lat pairs (length {numbers})"));
    }
    if !edges.len().is_multiple_of(2) {
        return Err(format!(
            "network edges must be node index pairs (length {})",
            edges.len()
        ));
    }

    let nodes = numbers / 2;

    if let Some((at, bad)) = edges.iter().enumerate().find(|&(_, &node)| node as usize >= nodes) {
        return Err(format!(
            "network edge {} refers to node {bad}, of {nodes} nodes",
            at / 2
        ));
    }

    Ok(())
}

/// The costs as uploaded (two per edge, for `edges` edges at most): not a number or past `CLOSED`, closed
#[must_use]
pub fn clamp_costs(costs: &[f32], edges: usize) -> Vec<f32> {
    costs
        .iter()
        .take(edges * 2)
        .map(|&c| if c.is_nan() { CLOSED } else { c.min(CLOSED) })
        .collect()
}

/// The width factor of each of `edges` edges as uploaded: those given, 1 for the others (and one at least)
#[must_use]
pub fn edge_scales(given: Option<&[f32]>, edges: usize) -> Vec<f32> {
    let mut all = vec![1.0f32; edges.max(1)];

    if let Some(s) = given {
        let n = s.len().min(all.len());

        all[..n].copy_from_slice(&s[..n]);
    }

    all
}

/// The ramp used without one given: green to red, five stops
const DEFAULT_RAMP: [[f32; 3]; 5] = [
    [0.000, 0.659, 0.420],
    [0.608, 0.827, 0.294],
    [1.000, 0.824, 0.247],
    [1.000, 0.549, 0.196],
    [0.910, 0.220, 0.310],
];

/// The ramp used without one given: `DEFAULT_RAMP` over `RAMP_TEXELS` RGBA texels
#[must_use]
pub fn default_ramp() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(RAMP_TEXELS * 4);

    for i in 0..RAMP_TEXELS {
        let t = i as f32 / (RAMP_TEXELS - 1) as f32 * 4.0;
        let k = (t.floor() as usize).min(3);
        let f = t - k as f32;
        let (a, b) = (DEFAULT_RAMP[k], DEFAULT_RAMP[k + 1]);

        for c in 0..3 {
            rgba.push(((a[c] + (b[c] - a[c]) * f) * 255.0).round() as u8);
        }
        rgba.push(255);
    }

    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_checked_before_any_upload() {
        assert_eq!(check(6, &[0, 1, 1, 2]), Ok(()));

        let refused = |numbers, edges: &[u32]| check(numbers, edges).unwrap_err();

        assert_eq!(refused(3, &[0, 1]), "network nodes must be lon, lat pairs (length 3)");
        assert_eq!(
            refused(6, &[0, 1, 2]),
            "network edges must be node index pairs (length 3)"
        );
        assert_eq!(refused(6, &[0, 1, 1, 3]), "network edge 1 refers to node 3, of 3 nodes");
        // Whatever the length
        assert!(check(2, &vec![0; 2 * 4096 + 1]).is_err());
    }

    #[test]
    fn points_stand_round_their_origin() {
        let points = points_from(DVec2::new(0.5, 0.25), &[0.0, 0.0, 0.125, -0.125, 9.0]);

        assert_eq!(points, [0.5, 0.25, 0.625, 0.125]);
    }

    #[test]
    fn costs_not_numbers_are_closed() {
        let c = clamp_costs(&[1.0, f32::NAN, f32::INFINITY, 2.0, 9.0], 2);

        assert_eq!(c, vec![1.0, CLOSED, CLOSED, 2.0]);
        assert_eq!(edge_scales(Some(&[2.0]), 3), vec![2.0, 1.0, 1.0]);
        assert_eq!(edge_scales(None, 0), vec![1.0]);
    }

    #[test]
    fn the_default_ramp_runs_green_to_red() {
        let r = default_ramp();

        assert_eq!(r.len(), 1024);
        assert_eq!(&r[..4], &[0, 168, 107, 255]);
        assert_eq!(&r[1020..], &[232, 56, 79, 255]);
    }
}
