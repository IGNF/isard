//! Domain · widgets — the minimap: the view of a second, smaller map that follows the map a few levels out, flat and
//! north up, and the outline of what the map shows drawn on it; does not make the second map nor draw.

/// What the minimap looks at: the map's centre, a few levels out, flat and north up
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapView {
    /// Longitude and latitude, degrees: the map's centre
    pub center: [f64; 2],
    /// Zoom level, never under 0
    pub zoom: f64,
    /// Degrees from the vertical: 0, looking straight down
    pub pitch: f64,
    /// Degrees clockwise from north: 0, north up
    pub bearing: f64,
}

impl MinimapView {
    /// The minimap's view `zoom_offset` levels out from a map's at `center` and `zoom`
    #[must_use]
    pub fn following(center: [f64; 2], zoom: f64, zoom_offset: f64) -> Self {
        Self {
            center,
            zoom: (zoom - zoom_offset).max(0.0),
            pitch: 0.0,
            bearing: 0.0,
        }
    }
}

/// The outline of what the map shows, `[west, south, east, north]` in degrees: the rectangle's corners walked round
/// from the south-west, closed (five longitude and latitude pairs)
#[must_use]
pub fn outline([west, south, east, north]: [f64; 4]) -> [[f64; 2]; 5] {
    [
        [west, south],
        [east, south],
        [east, north],
        [west, north],
        [west, south],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_a_few_levels_out_never_under_zero() {
        let view = MinimapView::following([2.35, 48.85], 12.5, 4.0);

        assert_eq!(view.center, [2.35, 48.85]);
        assert_eq!(view.zoom, 8.5);
        assert_eq!(MinimapView::following([0.0, 0.0], 2.0, 4.0).zoom, 0.0);
    }

    #[test]
    fn the_outline_closes_round_the_bounds() {
        let ring = outline([2.0, 48.0, 3.0, 49.0]);

        assert_eq!(ring[0], ring[4]);
        assert_eq!(ring[2], [3.0, 49.0]);
    }
}
