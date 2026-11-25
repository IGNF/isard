//! The types the public API's declarations are written with, as Rust says them: a value styled per feature, a size
//! that may follow the zoom, a color. Their TypeScript names are isard's targets' (`scripts/build/api/model.ts`) (`Styled<T, P>`, `Size`,
//! `string`)

/// A value for all the features, or one for each (a function of its properties, or an expression)
pub enum Styled<T> {
    /// The same for every feature
    Value(T),
    /// Evaluated for each feature (on the page: a function or an expression)
    PerFeature,
}

/// A size: a constant, or zoom stops (zoom, value)
pub enum Size {
    /// The same at every zoom
    Value(f64),
    /// Interpolated between these zooms
    Stops(Vec<(f64, f64)>),
}

/// A CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`
pub struct Color(pub String);

/// A value only the page holds (a GeoJSON object, a function, a GeoArrow table): its TypeScript type is the field's
/// `ts`
pub struct Page;
