# Domain crates

What to show and by which rules: the map's base tools, the data types it displays, the computations on the scene, the
remote services, the widgets' logic, and the geodesy. A domain crate may depend on the domain, the technique and the
systems; it does not rewrite what the engine does, it sets its parameters.

- [`analysis`](analysis/) (`isard-analysis`): computations on what the map shows; today the wind through a city's
  streets (`street_wind`).
- [`geodesy`](geodesy/) (`isard-geodesy`): ellipsoids, the geoid, the projections, ECEF and east-north-up frames.
- [`layers`](layers/) (`isard-layers`): the data types the map displays and their sources; today the vector tiles'
  MVT read into columns (`vector_tiles::mvt`).
- [`map`](map/) (`isard-map`): the map; today its time: ISO and CF dates, series of steps, the map's clock, the sun's
  position.
- [`services`](services/) (`isard-services`): remote services, one question and one answer each, over the `Fetch`
  port: geocoding, routes and isochrones, altitudes at points, catalogs (WMTS capabilities, OGC API collections); the
  Géoplateforme's by default.
- [`widgets`](widgets/) (`isard-widgets`): the logic of the map's widgets, without drawing them; today the scale
  bar's length and width.

The crates still to come here, and what each holds: [the target architecture](../../docs/contribute/target.md).
