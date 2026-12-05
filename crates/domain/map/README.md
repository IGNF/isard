# isard-map

> **The map, pure.** No GPU, no browser, no I/O. For now its time: the dates the files and the features give, the
> step of a series shown at a time, the map's clock, the sun's position. The layers, their order and the camera join it
> with the slices that port them ([the target architecture](../../../docs/contribute/target.md)).

```mermaid
flowchart LR
  time["isard-map::time<br/>dates · steps · clock · sun"]
  time --> weather["the weather crate<br/>a GRIB2 or NetCDF file's times"]
  time --> sdk["isard_map_bg.wasm (bindings/map)<br/>GeoMap's clock, sunPosition, a raster's {time}"]
  time --> native["the native app<br/>its sun at a date"]
```

```sh
cargo test -p isard-map     # the unit tests, and the references (tests/: ecCodes and cftime, NREL's SPA, the TypeScript clock)
```

| Module | |
|---|---|
| `time::dates` | civil dates to milliseconds since 1970 and back, a CF time's units (`hours since 2026-10-22 00:00:00`), checked against ecCodes and cftime (`tests/dates.rs`) |
| `time::steps` | a series of dates sorted: the step at or before a time, the next one, the two around it |
| `time::clock` | the map's clock: set by hand, running at a speed over a range (looping or not), or from step to step, each held a while; moved forward by `advance(now)` with the frames' time, checked against the TypeScript clock it replaced (`tests/clock.rs`) |
| `time::sun` | the sun's azimuth and altitude at a place and time (within 0.05° of NREL's SPA from 1950 to 2050, `tests/sun.rs`), the night under it |

Times are milliseconds since 1970 (UTC) in an `f64`, as JavaScript's `Date` keeps them: nothing to convert at the
boundary, a tenth of a microsecond of precision.

## Dependencies

`isard-map` is of the domain level: it may import the technique and the systems, and today it imports no isard crate
at all (only `serde_json` in its tests). It is pure like the other domain crates (`scripts/lint/dependency-rule.ts`),
so the same code runs in the page, in the native app and in the command line. It is imported by `isard-weather` and
`isard-tools` (the CF dates of a file's times), by the map module `isard-bindings-map` (`bindings/map`, which exposes
it to JavaScript) and by the native app (its sun). Nothing of the engine or the renderer is imported here: they ask the
map for the time and the sun, the map never asks them for anything.

## Layout

`src/lib.rs` holds only the module list; each trade of the map is a folder of its own (`time/` today, the camera and
the layers' order later), so that a team changes the clock or the sun without reading the rest. Inside `time/` one file
holds one notion (`dates`, `steps`, `clock`, `sun`), its unit tests inline at the end. The tests that compare with an
external reference are in `tests/` and go through the public API only; their reference cases are the repository's
(`tests/fixtures/`), shared with the SDK's tests. The feature-dates reading (`util/feature-time.ts`) is not here yet:
it stays in TypeScript until the features' columns (slice 20).
