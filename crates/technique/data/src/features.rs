//! The features the engine draws: what a feature's attributes hold, whatever format they were read from (a vector
//! tile's properties, a 3D tile's batch or property table, an IFC element's property sets).

/// The value of a feature's property
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    /// No value: not given, its no-data value, or a type kept out (a vector, a matrix, a list, a table)
    Null,
    /// A boolean
    Bool(bool),
    /// A number (integers widened to f64)
    Number(f64),
    /// A text: a string, an identifier, an enumeration's name
    Text(String),
}
