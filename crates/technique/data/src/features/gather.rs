//! The features of several reads gathered into one layer's columns, each feature once by its id: a WFS read tile by
//! tile, where a feature crossing tiles comes in each. The columns are copied as they are held (numbers into numbers,
//! texts into texts), not value by value: a view's tiles hold some hundred thousand features.

use super::attributes::{Attributes, Column};
use super::geometry::{Geometry, Kind};
use super::{Features, PropertyValue};
use std::collections::{HashMap, HashSet};

/// A feature's id as a key: a number by its bits, a text, a boolean
#[derive(PartialEq, Eq, Hash)]
enum Id<'a> {
    Number(u64),
    Text(&'a str),
    Bool(bool),
}

impl<'a> Id<'a> {
    /// The key of an id; None for a feature without one (always kept)
    fn of(id: &'a PropertyValue) -> Option<Self> {
        match id {
            PropertyValue::Null => None,
            PropertyValue::Number(n) => Some(Self::Number(n.to_bits())),
            PropertyValue::Text(t) => Some(Self::Text(t)),
            PropertyValue::Bool(b) => Some(Self::Bool(*b)),
        }
    }
}

/// The features `gather` keeps of each part, by their index in it: those whose id did not come before
#[must_use]
pub fn kept(parts: &[&Features]) -> Vec<Vec<usize>> {
    let mut seen = HashSet::new();

    parts
        .iter()
        .map(|part| {
            let count = part.geometry.features();

            (0..count)
                .filter(|&i| {
                    let id = part.ids.as_ref().and_then(|ids| ids.get(i)).and_then(Id::of);

                    id.is_none_or(|id| seen.insert(id))
                })
                .collect()
        })
        .collect()
}

/// The features of `parts` (all of `kind`) as one, in their order, a feature whose id came before left out. Their
/// CRS is the first part's
#[must_use]
pub fn gather(parts: &[&Features], kind: Kind) -> Features {
    let kept = kept(parts);

    Features {
        geometry: gather_geometry(parts, &kept, kind),
        attributes: gather_attributes(parts, &kept),
        ids: parts.iter().any(|part| part.ids.is_some()).then(|| {
            parts
                .iter()
                .zip(&kept)
                .flat_map(|(part, kept)| {
                    kept.iter().map(|&i| {
                        part.ids
                            .as_ref()
                            .and_then(|ids| ids.get(i))
                            .cloned()
                            .unwrap_or(PropertyValue::Null)
                    })
                })
                .collect()
        }),
        crs: parts.first().and_then(|part| part.crs.clone()),
    }
}

/// The geometry of the features kept, their offsets moved to where their entries land
fn gather_geometry(parts: &[&Features], kept: &[Vec<usize>], kind: Kind) -> Geometry {
    let levels = kind.levels();
    let mut out = Geometry {
        kind,
        positions: Vec::new(),
        heights: parts.iter().any(|part| part.geometry.heights.is_some()).then(Vec::new),
        offsets: vec![Vec::new(); levels],
    };

    for (part, kept) in parts.iter().zip(kept) {
        let geometry = &part.geometry;

        for &feature in kept {
            // From the feature down: at each level, the entries it spans, each pointing at its first entry of the next
            // level (or position) as it lands in `out`
            let mut range = feature..feature + 1;

            for level in 0..levels {
                let offsets = &geometry.offsets[level];
                let (first, last) = (offsets[range.start] as usize, offsets[range.end] as usize);
                let landed = if level + 1 < levels {
                    out.offsets[level + 1].len()
                } else {
                    out.positions.len() / 2
                };

                for entry in range {
                    out.offsets[level].push((landed + offsets[entry] as usize - first) as u32);
                }
                range = first..last;
            }

            out.positions
                .extend_from_slice(&geometry.positions[2 * range.start..2 * range.end]);
            if let Some(heights) = &mut out.heights {
                match &geometry.heights {
                    Some(given) => heights.extend_from_slice(&given[range]),
                    None => heights.resize(heights.len() + range.len(), 0.0),
                }
            }
        }
    }

    // Each level closed by the end of what it splits
    for level in 0..levels {
        let end = if level + 1 < levels {
            out.offsets[level + 1].len()
        } else {
            out.positions.len() / 2
        };

        out.offsets[level].push(end as u32);
    }

    out
}

/// The attributes of the features kept: every name of every part, in the order first met, null where a part has none
fn gather_attributes(parts: &[&Features], kept: &[Vec<usize>]) -> Attributes {
    let mut names: Vec<String> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();

    for part in parts {
        for name in &part.attributes.names {
            if !index.contains_key(name.as_str()) {
                index.insert(name, names.len());
                names.push(name.clone());
            }
        }
    }

    let columns = names
        .iter()
        .map(|name| {
            let columns: Vec<Option<&Column>> = parts.iter().map(|part| part.attributes.column(name)).collect();

            gather_column(&columns, kept)
        })
        .collect();

    Attributes { names, columns }
}

/// One attribute's column of the features kept, from each part's (None where a part has not this attribute)
fn gather_column(columns: &[Option<&Column>], kept: &[Vec<usize>]) -> Column {
    let all = |held: fn(&Column) -> bool| columns.iter().flatten().all(|c| held(c));

    if all(|c| matches!(c, Column::Numbers { .. })) {
        let mut values = Vec::new();
        let mut valid = Vec::new();

        for (column, kept) in columns.iter().zip(kept) {
            for &i in kept {
                let value = match column {
                    Some(Column::Numbers { values, valid }) => valid.as_ref().is_none_or(|v| v[i]).then(|| values[i]),
                    _ => None,
                };

                values.push(value.unwrap_or(0.0));
                valid.push(value.is_some());
            }
        }

        return Column::Numbers {
            values,
            valid: (!valid.iter().all(|&v| v)).then_some(valid),
        };
    }
    if all(|c| matches!(c, Column::Texts { .. })) {
        let mut offsets = vec![0];
        let mut text = String::new();
        let mut valid = Vec::new();

        for (column, kept) in columns.iter().zip(kept) {
            for &i in kept {
                let value = match column {
                    Some(Column::Texts { offsets, text, valid }) if valid.as_ref().is_none_or(|v| v[i]) => {
                        Some(&text[offsets[i] as usize..offsets[i + 1] as usize])
                    }
                    _ => None,
                };

                text.push_str(value.unwrap_or(""));
                offsets.push(text.len() as u32);
                valid.push(value.is_some());
            }
        }

        return Column::Texts {
            offsets,
            text,
            valid: (!valid.iter().all(|&v| v)).then_some(valid),
        };
    }

    // Of mixed types from a part to another: value by value
    let values = columns
        .iter()
        .zip(kept)
        .flat_map(|(column, kept)| {
            kept.iter()
                .map(move |&i| column.map_or(PropertyValue::Null, |c| c.value(i)))
        })
        .collect();

    Column::from_values(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::formats::geojson;

    fn read(json: &str, kind: Kind) -> Features {
        geojson::read(json.as_bytes(), kind).unwrap()
    }

    #[test]
    fn a_feature_crossing_tiles_is_kept_once_by_its_id() {
        let west = read(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","id":"a","properties":{"h":3,"name":"A"},"geometry":{"type":"Point","coordinates":[1,2]}},
                {"type":"Feature","id":"b","properties":{"h":4},"geometry":{"type":"Point","coordinates":[3,4]}}]}"#,
            Kind::Points,
        );
        let east = read(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","id":"b","properties":{"h":4},"geometry":{"type":"Point","coordinates":[3,4]}},
                {"type":"Feature","properties":{"h":5,"name":"C","kind":"x"},"geometry":{"type":"Point","coordinates":[5,6,7]}}]}"#,
            Kind::Points,
        );
        let gathered = gather(&[&west, &east], Kind::Points);

        assert_eq!(gathered.geometry.positions, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(gathered.geometry.heights, Some(vec![0.0, 0.0, 7.0]));
        assert_eq!(gathered.geometry.offsets, [vec![0, 1, 2, 3]]);
        assert_eq!(gathered.attributes.names, ["h", "name", "kind"]);
        assert_eq!(
            (0..3).map(|i| gathered.attributes.value("h", i)).collect::<Vec<_>>(),
            [3.0, 4.0, 5.0].map(PropertyValue::Number)
        );
        assert_eq!(gathered.attributes.value("name", 1), PropertyValue::Null);
        assert_eq!(
            gathered.attributes.value("name", 2),
            PropertyValue::Text("C".to_owned())
        );
        assert_eq!(gathered.attributes.value("kind", 0), PropertyValue::Null);
        assert_eq!(
            gathered.ids,
            Some(vec![
                PropertyValue::Text("a".to_owned()),
                PropertyValue::Text("b".to_owned()),
                PropertyValue::Null
            ])
        );
        // What each feature kept is in its tile: the second tile's first feature came before
        assert_eq!(kept(&[&west, &east]), [vec![0, 1], vec![1]]);
    }

    #[test]
    fn polygons_keep_their_rings_where_they_land() {
        let square =
            r#"{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]],[[0.2,0.2],[0.4,0.2],[0.2,0.4],[0.2,0.2]]]}"#;
        let triangle = r#"{"type":"Polygon","coordinates":[[[5,5],[6,5],[5,6],[5,5]]]}"#;
        let first = read(
            &format!(
                r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","id":1,"properties":{{}},"geometry":{square}}}]}}"#
            ),
            Kind::Polygons,
        );
        let second = read(
            &format!(
                r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","id":1,"properties":{{}},"geometry":{square}}},{{"type":"Feature","id":2,"properties":{{}},"geometry":{triangle}}}]}}"#
            ),
            Kind::Polygons,
        );
        let gathered = gather(&[&first, &second], Kind::Polygons);

        assert_eq!(gathered.geometry.features(), 2);
        assert_eq!(
            gathered.geometry.offsets,
            [vec![0, 1, 2], vec![0, 2, 3], vec![0, 4, 8, 12]]
        );
        assert_eq!(
            &gathered.geometry.positions[16..],
            [5.0, 5.0, 6.0, 5.0, 5.0, 6.0, 5.0, 5.0]
        );
    }

    #[test]
    fn a_property_of_another_type_in_another_tile_is_kept_value_by_value() {
        let numbers = read(
            r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"v":1},"geometry":{"type":"Point","coordinates":[0,0]}}]}"#,
            Kind::Points,
        );
        let texts = read(
            r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"v":"x"},"geometry":{"type":"Point","coordinates":[0,0]}}]}"#,
            Kind::Points,
        );
        let gathered = gather(&[&numbers, &texts], Kind::Points);

        assert_eq!(gathered.attributes.value("v", 0), PropertyValue::Number(1.0));
        assert_eq!(gathered.attributes.value("v", 1), PropertyValue::Text("x".to_owned()));
    }
}
