# isard-data

> **The data the engine draws, with their style, without knowing where they come from.** No MapLibre style, no tile
> format: the domain crates fill them, the engine draws them. Pure Rust: no GPU, no browser, no I/O.

```sh
cargo test -p isard-data
```

| Module | |
|---|---|
| `style` | the style of each feature as the engine draws it, a struct of named values per primitive (fill, line, circle, extrusion) at the four zooms of its tile: `isard-layers::maplibre_style` writes them, `isard-graphic-engine::renderer` packs them into texels; a tile's styles cross from the vector tiles module to the engine as floats (`TileStyles::to_floats`), the only place where a value has an offset |
| `style::layer` | how a vector layer draws a style layer at every zoom: `LayerRule` (what it draws, its zoom range, visibility, the values that follow the zoom), `ZoomCurve` (a value as stops, linear between them) and `LayerAtZoom` (the rule evaluated at the frame's zoom, so that a value moves with the camera and not by steps) |
| `features` | a layer's features in columns (`Features`): their geometry in GeoArrow's layout (`Geometry`: points, lines or polygons, positions in the data's CRS, heights apart, offsets per level, written by `GeometryWriter`), their attributes a typed column per property (`Attributes`, `Column`), their ids when the data gives some; `PropertyValue`, the value of a feature's property whatever its format (read also from 3D Tiles' metadata: `isard-layers::city::tiles3d::metadata`) |
| `features::formats` | the formats read into those columns, never into an object per feature: GeoJSON's bytes (`geojson`, one pass with serde, a nested property kept as its JSON text as MapLibre does), a GeoArrow geometry column's buffers (`geoarrow`, found by its extension or GeoParquet's metadata), WKB (`wkb`), KML, GPX, CSV, TopoJSON and Shapefile (`kml`, `gpx`, `csv`, `topojson`, `shapefile`; `wkt` a CSV's geometry, `xml` what KML and GPX share) |
| `grids` | values on a regular grid in longitudes and latitudes at times, as a weather file gives them |
| `zip` | the entries of a zip archive, inflated (a zipped Shapefile, a SOG file) |
| `bounds` | the memory a size read from a file may take: checked before an allocation, and streams inflated within it |
