//! The features of a tile standing at the map's time only, by the dates in their properties (`FeatureTime`): the others
//! hidden in the tile's table of colors

use crate::city::tiles3d::metadata::Properties;
use isard_data::features::PropertyValue;
use isard_map::time::dates;
use isard_map::time::feature_time::{FeatureTime, span, stands_at};

/// The color of a feature that is hidden (an alpha of 1/255, as `tiles3d.wgsl` reads it)
const HIDDEN: [u8; 4] = [0, 0, 0, 1];

/// When each feature of a tile stands (`span`), by the dates `time` names in its properties
pub(super) fn feature_spans(properties: &Properties, time: &FeatureTime) -> Vec<[f64; 2]> {
    let columns = time
        .properties()
        .map(|property| properties.names.iter().position(|name| Some(name.as_str()) == property));

    properties
        .features
        .iter()
        .map(|feature| {
            span(columns.map(|column| match feature.get(column?)? {
                PropertyValue::Number(number) => dates::of_property(Some(*number), None),
                PropertyValue::Text(text) => dates::of_property(None, Some(text)),
                PropertyValue::Null | PropertyValue::Bool(_) => None,
            }))
        })
        .collect()
}

/// Hides in `rgba` (four bytes a feature) the features that do not stand at `now` (ms since 1970) by their `spans`
/// (`feature_spans`). Returns the times around `now` between which the same features stand: from the last of their
/// dates passed (included) until the next one (excluded), infinite where there is none
pub(super) fn hide_absent(rgba: &mut [u8], spans: &[[f64; 2]], now: f64) -> [f64; 2] {
    let (mut last_passed, mut next) = (f64::NEG_INFINITY, f64::INFINITY);

    for (color, &span) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(spans) {
        if !stands_at(span, now) {
            *color = HIDDEN;
        }
        for date in span {
            if date <= now {
                last_passed = last_passed.max(date);
            } else {
                next = next.min(date);
            }
        }
    }

    [last_passed, next]
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER_COLOR: [u8; 4] = [0; 4];

    /// The start of a year (ms since 1970)
    fn year(year: i64) -> f64 {
        dates::millis(year, 1, 1, 0.0)
    }

    /// The colors, and the times between which they hold, of buildings built in 1900 (demolished in 2000), in 1950, and
    /// at a date not known, in the layer's color but for those hidden at `now`
    fn colors_at(now: f64) -> ([[u8; 4]; 3], [f64; 2]) {
        let number = |year: f64| PropertyValue::Number(year);
        let properties = Properties {
            names: ["built", "gone"].map(str::to_owned).to_vec(),
            features: vec![
                vec![number(1900.0), PropertyValue::Text("2000-01-01".to_owned())],
                vec![number(1950.0), PropertyValue::Null],
                vec![PropertyValue::Text("soon".to_owned()), PropertyValue::Bool(true)],
            ],
        };
        let time = FeatureTime {
            start: Some("built".to_owned()),
            end: Some("gone".to_owned()),
        };
        let mut colors = [LAYER_COLOR; 3];
        let held = hide_absent(colors.as_flattened_mut(), &feature_spans(&properties, &time), now);

        (colors, held)
    }

    #[test]
    fn a_feature_is_hidden_before_its_start_and_from_its_end() {
        assert_eq!(colors_at(year(1899)).0, [HIDDEN, HIDDEN, LAYER_COLOR]);
        assert_eq!(colors_at(year(1900)).0, [LAYER_COLOR, HIDDEN, LAYER_COLOR]);
        assert_eq!(colors_at(year(1960)).0, [LAYER_COLOR; 3]);
        assert_eq!(colors_at(year(2000)).0, [HIDDEN, LAYER_COLOR, LAYER_COLOR]);
    }

    #[test]
    fn the_same_features_stand_until_the_time_crosses_one_of_their_dates() {
        assert_eq!(colors_at(year(1899)).1, [f64::NEG_INFINITY, year(1900)]);
        assert_eq!(colors_at(year(1900)).1, [year(1900), year(1950)]);
        assert_eq!(colors_at(year(1960)).1, [year(1950), year(2000)]);
        assert_eq!(colors_at(year(2010)).1, [year(2000), f64::INFINITY]);
    }

    #[test]
    fn a_property_the_tile_does_not_have_hides_nothing() {
        let properties = Properties {
            names: vec!["height".to_owned()],
            features: vec![vec![PropertyValue::Number(12.0)]],
        };
        let time = FeatureTime {
            start: Some("built".to_owned()),
            end: None,
        };
        let mut color = LAYER_COLOR;

        assert_eq!(
            hide_absent(&mut color, &feature_spans(&properties, &time), 0.0),
            [f64::NEG_INFINITY, f64::INFINITY]
        );
        assert_eq!(color, LAYER_COLOR);
    }
}
