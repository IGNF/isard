# Domain crates

What to show and by which rules: the map's base tools, the data types it displays, the computations on the scene, the
remote services, the widgets' logic, and the geodesy. A domain crate may depend on the domain, the technique and the
systems; it does not rewrite what the engine does, it sets its parameters.

- [`analysis`](analysis/) (`isard-analysis`): computations on what the map shows: the wind through a city's streets
  (`street_wind`) and visibility (`visibility`).
- [`geodesy`](geodesy/) (`isard-geodesy`): ellipsoids, the geoid, the projections, ECEF and east-north-up frames.
- [`layers`](layers/) (`isard-layers`): the data types the map displays and their sources, one folder per trade:
  vector tiles, rasters, labels, 3D Tiles and models, point clouds, relief, networks, defense and the others.
- [`map`](map/) (`isard-map`): the map: the camera, how it moves, the ground, its time (ISO and CF dates, series of
  steps, the clock, the sun's position) and the layers' order.
- [`services`](services/) (`isard-services`): remote services, one question and one answer each, over the `Fetch`
  port: geocoding, routes and isochrones, altitudes at points, catalogs (WMTS capabilities, OGC API collections); the
  Géoplateforme's by default.
- [`widgets`](widgets/) (`isard-widgets`): the logic of the map's widgets, without drawing them: the scale bar,
  the coordinates' text, the minimap's view.

Why these crates: [the architecture decisions](../../docs/contribute/decisions.md#ten-crates).
