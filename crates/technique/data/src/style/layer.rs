//! How a vector layer draws each of its style layers at every zoom (`LayerRule`): what it draws, its zoom range and
//! visibility, and the values that follow the zoom as curves (opacity, caps, joins, translation, dashes). Written by
//! the domain from a style (`isard-layers::maplibre_style::rule`), evaluated by the renderer at the frame's zoom
//! (`LayerRule::at`), so that a value following the zoom moves with the camera and not by steps.

/// A value that follows the zoom: its values at some zooms, in order of zoom, linear between them, the first before
/// them and the last past them
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomCurve {
    /// Zoom and value, the zooms rising
    pub stops: Vec<[f32; 2]>,
}

impl ZoomCurve {
    /// The same value at every zoom
    #[must_use]
    pub fn constant(value: f32) -> Self {
        Self {
            stops: vec![[0.0, value]],
        }
    }

    /// Its value at `zoom` (0 for a curve without stops)
    #[must_use]
    pub fn at(&self, zoom: f64) -> f32 {
        let zoom = zoom as f32;
        let after = self.stops.partition_point(|[z, _]| *z <= zoom);

        match (
            after.checked_sub(1).map(|i| self.stops[i]),
            self.stops.get(after).copied(),
        ) {
            (Some([z0, v0]), Some([z1, v1])) => v0 + (v1 - v0) * (zoom - z0) / (z1 - z0),
            (Some([_, v]), None) | (None, Some([_, v])) => v,
            (None, None) => 0.0,
        }
    }
}

/// What a style layer draws
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Polygons (a style's `fill` and `background` layers)
    Fill,
    /// Polylines (a style's `line` layers)
    Line,
    /// Polygons raised into blocks (a style's `fill-extrusion` layers): their height and base height are the features'
    Extrusion,
    /// Points drawn as circles facing the screen (a style's `circle` layers)
    Circle,
}

/// The ends of a line
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// Cut square at the end
    Butt,
    /// A half disc past the end
    Round,
    /// A half square past the end
    Square,
}

/// Where two pieces of a line meet
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// A disc
    Round,
    /// The pieces' edges carried on to where they cross (bevelled past the miter limit)
    Miter,
    /// The corner cut
    Bevel,
}

/// How a vector layer draws one of its style layers, at every zoom
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of a style layer, as MapLibre's"
)]
pub struct LayerRule {
    /// Fill, line, extrusion or circle
    pub kind: Kind,
    /// Drawn from this zoom
    pub min_zoom: f64,
    /// Drawn below this zoom
    pub max_zoom: f64,
    /// Shown (else drawn at no zoom)
    pub visible: bool,
    /// Its opacity when it depends on the zoom only (else 1: the features' colors hold it)
    pub opacity: ZoomCurve,
    /// Its lines' ends, the nearest of `Cap`'s order (0 butt, 1 round, 2 square)
    pub cap: ZoomCurve,
    /// Its lines' joins, the nearest of `Join`'s order (0 round, 1 miter, 2 bevel)
    pub join: ZoomCurve,
    /// A miter longer than this many line widths is bevelled
    pub miter_limit: ZoomCurve,
    /// How far its fills or lines move along the ground, x east and y south (CSS pixels at the zoom), or in the
    /// screen's directions when `translate_viewport`
    pub translate: [ZoomCurve; 2],
    /// Its translation keeps its direction on the screen as the map turns
    pub translate_viewport: bool,
    /// Its fills have patterns: over the relief they read the ground's depth
    pub patterned: bool,
    /// Its lines glow at night (streets)
    pub lit: bool,
    /// Dash, gap, dash, gap (line widths); all 0: solid
    pub dash: [ZoomCurve; 4],
}

/// A style layer's values at one zoom (`LayerRule::at`)
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of a style layer, as MapLibre's"
)]
pub struct LayerAtZoom {
    /// Fill, line, extrusion or circle
    pub kind: Kind,
    /// Drawn at this zoom: visible and within its range
    pub shows: bool,
    /// From 0 to 1
    pub opacity: f32,
    /// Its lines' ends
    pub cap: Cap,
    /// Its lines' joins
    pub join: Join,
    /// At least 1
    pub miter_limit: f32,
    /// CSS pixels, x east and y south (or in the screen's directions when `translate_viewport`)
    pub translate: [f32; 2],
    /// Its translation keeps its direction on the screen
    pub translate_viewport: bool,
    /// Its fills have patterns
    pub patterned: bool,
    /// Its lines glow at night
    pub lit: bool,
    /// Dash, gap, dash, gap (line widths, none negative); all 0: solid
    pub dash: [f32; 4],
}

impl LayerRule {
    /// A style layer drawing `kind` with MapLibre's defaults: shown at every zoom, opaque, butt caps, miter joins
    /// bevelled past 2 line widths, not moved, solid, not lit
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            min_zoom: 0.0,
            max_zoom: 24.0,
            visible: true,
            opacity: ZoomCurve::constant(1.0),
            cap: ZoomCurve::constant(0.0),
            join: ZoomCurve::constant(1.0),
            miter_limit: ZoomCurve::constant(2.0),
            translate: [ZoomCurve::constant(0.0), ZoomCurve::constant(0.0)],
            translate_viewport: false,
            patterned: false,
            lit: false,
            dash: [0.0; 4].map(ZoomCurve::constant),
        }
    }

    /// Its values at `zoom` (the frame's)
    #[must_use]
    pub fn at(&self, zoom: f64) -> LayerAtZoom {
        let code = |curve: &ZoomCurve| curve.at(zoom).round();

        LayerAtZoom {
            kind: self.kind,
            shows: self.visible && zoom >= self.min_zoom && zoom < self.max_zoom,
            opacity: self.opacity.at(zoom).clamp(0.0, 1.0),
            cap: match code(&self.cap) {
                1.0 => Cap::Round,
                2.0 => Cap::Square,
                _ => Cap::Butt,
            },
            join: match code(&self.join) {
                0.0 => Join::Round,
                2.0 => Join::Bevel,
                _ => Join::Miter,
            },
            miter_limit: self.miter_limit.at(zoom).max(1.0),
            translate: self.translate.each_ref().map(|c| c.at(zoom)),
            translate_viewport: self.translate_viewport,
            patterned: self.patterned,
            lit: self.lit,
            dash: self.dash.each_ref().map(|c| c.at(zoom).max(0.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_is_linear_between_its_stops_and_flat_past_them() {
        let curve = ZoomCurve {
            stops: vec![[8.0, 0.0], [10.0, 1.0]],
        };

        assert_eq!(
            [7.0, 8.0, 9.0, 10.0, 12.0].map(|z| curve.at(z)),
            [0.0, 0.0, 0.5, 1.0, 1.0]
        );
        assert_eq!(ZoomCurve::constant(3.0).at(20.0), 3.0);
        assert_eq!(ZoomCurve { stops: Vec::new() }.at(5.0), 0.0);
    }

    #[test]
    fn a_rule_at_a_zoom_shows_within_its_range_its_codes_the_nearest() {
        let rule = LayerRule {
            kind: Kind::Line,
            min_zoom: 5.0,
            max_zoom: 14.0,
            visible: true,
            opacity: ZoomCurve::constant(2.0),
            cap: ZoomCurve {
                stops: vec![[11.99, 0.0], [12.0, 1.0]],
            },
            join: ZoomCurve::constant(2.0),
            miter_limit: ZoomCurve::constant(0.5),
            translate: [ZoomCurve::constant(1.0), ZoomCurve::constant(-2.0)],
            translate_viewport: false,
            patterned: false,
            lit: true,
            dash: [2.0, 1.0, -1.0, 0.0].map(ZoomCurve::constant),
        };

        assert!(!rule.at(4.9).shows && rule.at(5.0).shows && !rule.at(14.0).shows);
        assert_eq!(rule.at(11.0).cap, Cap::Butt);
        assert_eq!(rule.at(12.0).cap, Cap::Round);

        let at = rule.at(12.0);

        assert_eq!((at.opacity, at.join, at.miter_limit), (1.0, Join::Bevel, 1.0));
        assert_eq!((at.translate, at.dash), ([1.0, -2.0], [2.0, 1.0, 0.0, 0.0]));
    }
}
