# isard-services

> **Remote services, one question and one answer each.** Geocoding, routes, altitudes at points, catalogs, asked
> through the `Fetch` port of `isard-system`; the IGN Géoplateforme's by default, an application plugging its own.
> Pure Rust: no GPU, no browser.

```sh
cargo test -p isard-services      # the unit tests, and the contract on the servers' recorded answers (tests/answers.rs)
cargo bench -p isard-services     # what reading a completion, a route, WMTS capabilities, OGC API collections costs
```

| Module | |
|---|---|
| `geocoding` | `GeocodedPlace` (label, position, kind); the traits `Geocoder` (the places matching a text as it is typed) and `ReverseGeocoder` (the places at a position) |
| `routing` | `Route` (line, length, time, box) and `Isochrone` (polygons); the trait `Router`: a route between two places, the area reached within a time or a distance |
| `elevation` | the trait `Elevation`: the ground's altitude at points, NaN where the service has none |
| `catalog` | what a service offers, as it says it: `wmts` (a WMTS's capabilities, read as they stream) and `ogc_api` (an OGC API's collections, and a tileset's zooms, limits and tiling scheme, `read_tileset`); standards, a function each, no trait |
| `geoplateforme` | `Geoplateforme`: the traits above on the Géoplateforme's completion, reverse geocoding, routes and isochrones on the BD TOPO, altitudes (RGE ALTI); each answer read by a function of its own |

A tileset's tiling scheme becomes levels with `isard-layers`'s `xyz::tile_matrix_set` in the services module, not here: this crate stays free of the layers.

Who uses it: the SDK through the services module (`bindings/services`, `isard_services_bg.wasm`, loaded when a service
is first asked), whose declarations generate the SDK's functions (`geoplateformeGeocode`, `geoplateformeRoute`,
`wmtsCapabilities`…). What the map displays continuously (WMTS, WMS, 3D Tiles, point clouds, the Géoplateforme's
too) is a source, in `isard-layers`; neither `isard-map` nor `isard-layers` imports this crate
([the target architecture](../../../docs/contribute/target.md)).

## Checked against the servers

`tests/fixtures/services.json` lists requests to the Géoplateforme and to an OGC API service and what is read of their
answers; the answers themselves, recorded by `bun scripts/test/services-fixture.ts`, are in `tests/fixtures/services/`.
`tests/answers.rs` and the SDK's `packages/typescript/test/services/services.test.ts` answer each request from them (no
network): the same URLs asked, the same places, routes and altitudes read. The geocoding's cases were written by the
TypeScript of main before the port.
