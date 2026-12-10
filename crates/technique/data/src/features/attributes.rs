//! A layer's attributes in columns, one per property name, one value per feature: numbers and texts kept in typed
//! columns (GeoArrow's layout), the rest value by value. A value is read as a `PropertyValue`, whatever its column.

use super::PropertyValue;

/// The values of one property, one per feature
#[derive(Clone, Debug, PartialEq)]
pub enum Column {
    /// Numbers; `valid` false where a feature has none (null), None when all have one
    Numbers {
        /// One per feature (0 where invalid)
        values: Vec<f64>,
        /// Whether each feature has a value
        valid: Option<Vec<bool>>,
    },
    /// Texts: feature i's from `offsets[i]` to `offsets[i + 1]` in `text`
    Texts {
        /// Where each feature's text starts, in bytes, one more than the features
        offsets: Vec<u32>,
        /// The texts end to end
        text: String,
        /// Whether each feature has a value
        valid: Option<Vec<bool>>,
    },
    /// Values of any type, one by one (booleans, or a property whose type changes from a feature to another)
    Values(Vec<PropertyValue>),
}

impl Column {
    /// How many features it has a value for
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Numbers { values, .. } => values.len(),
            Self::Texts { offsets, .. } => offsets.len().saturating_sub(1),
            Self::Values(values) => values.len(),
        }
    }

    /// Whether it has no value
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The value of a feature; Null past its end
    #[must_use]
    pub fn value(&self, index: usize) -> PropertyValue {
        let valid = |valid: &Option<Vec<bool>>| valid.as_ref().is_none_or(|v| v.get(index) == Some(&true));

        match self {
            Self::Numbers { values, valid: v } if valid(v) => values
                .get(index)
                .map_or(PropertyValue::Null, |&n| PropertyValue::Number(n)),
            Self::Texts {
                offsets,
                text,
                valid: v,
            } if valid(v) && index + 1 < offsets.len() => {
                let (start, end) = (offsets[index] as usize, offsets[index + 1] as usize);

                PropertyValue::Text(text[start..end].to_owned())
            }
            Self::Values(values) => values.get(index).cloned().unwrap_or(PropertyValue::Null),
            Self::Numbers { .. } | Self::Texts { .. } => PropertyValue::Null,
        }
    }

    /// Values one by one, as typed as they allow: numbers (and nulls) in a column of numbers, texts (and nulls) in a
    /// column of texts, the rest as they are
    #[must_use]
    pub fn from_values(values: Vec<PropertyValue>) -> Self {
        let all = |f: fn(&PropertyValue) -> bool| values.iter().all(|v| f(v) || *v == PropertyValue::Null);
        let some = values.iter().any(|v| *v != PropertyValue::Null);
        let valid = || {
            let valid: Vec<bool> = values.iter().map(|v| *v != PropertyValue::Null).collect();

            (!valid.iter().all(|&v| v)).then_some(valid)
        };

        if some && all(|v| matches!(v, PropertyValue::Number(_))) {
            let numbers = values
                .iter()
                .map(|v| if let PropertyValue::Number(n) = v { *n } else { 0.0 })
                .collect();

            return Self::Numbers {
                values: numbers,
                valid: valid(),
            };
        }
        if some && all(|v| matches!(v, PropertyValue::Text(_))) {
            let valid = valid();
            let mut offsets = Vec::with_capacity(values.len() + 1);
            let mut text = String::new();

            offsets.push(0);
            for value in values {
                if let PropertyValue::Text(t) = value {
                    text += &t;
                }
                offsets.push(text.len() as u32);
            }

            return Self::Texts { offsets, text, valid };
        }

        Self::Values(values)
    }
}

/// A layer's attributes: its columns by name, in the order their names were first met
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attributes {
    /// Each column's name
    pub names: Vec<String>,
    /// Each name's column
    pub columns: Vec<Column>,
}

impl Attributes {
    /// The column of a name
    #[must_use]
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.names.iter().position(|n| n == name).map(|i| &self.columns[i])
    }

    /// A feature's value of a property; Null for a name it does not have
    #[must_use]
    pub fn value(&self, name: &str, index: usize) -> PropertyValue {
        self.column(name).map_or(PropertyValue::Null, |c| c.value(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PropertyValue::{Bool, Null, Number, Text};

    #[test]
    fn numbers_and_texts_are_typed_the_rest_kept_as_it_is() {
        let numbers = Column::from_values(vec![Number(1.0), Null, Number(3.0)]);
        let texts = Column::from_values(vec![Text("é".into()), Text(String::new()), Null]);
        let mixed = Column::from_values(vec![Number(1.0), Bool(true)]);

        assert!(matches!(numbers, Column::Numbers { .. }));
        assert_eq!(
            [numbers.value(0), numbers.value(1), numbers.value(2)],
            [Number(1.0), Null, Number(3.0)]
        );
        assert!(matches!(texts, Column::Texts { .. }));
        assert_eq!(
            [texts.value(0), texts.value(1), texts.value(2)],
            [Text("é".into()), Text(String::new()), Null]
        );
        assert_eq!(mixed, Column::Values(vec![Number(1.0), Bool(true)]));
        assert_eq!(Column::from_values(vec![Null, Null]), Column::Values(vec![Null, Null]));
    }
}
