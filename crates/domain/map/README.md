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
cargo test -p isard-map     # the unit tests, and the references (tests/: ecCodes and cftime, NREL's SPA, Date.parse, the TypeScript clock)
```

| Module | |
|---|---|
| `time::dates` | civil dates to milliseconds since 1970 and back, a CF time's units (`hours since 2026-10-22 00:00:00`), a feature's date (a year, ISO 8601), checked against ecCodes, cftime and `Date.parse` (`tests/dates.rs`) |
| `time::steps` | a series of dates sorted: the step at or before a time, the next one, the two around it |
| `time::clock` | the map's clock: set by hand, running at a speed over a range (looping or not), or from step to step, each held a while; moved forward by `advance(now)` with the frames' time, checked against the TypeScript clock it replaced (`tests/clock.rs`) |
| `time::sun` | the sun's azimuth and altitude at a place and time (within 0.05° of NREL's SPA from 1950 to 2050, `tests/sun.rs`), the night under it |

Times are milliseconds since 1970 (UTC) in an `f64`, as JavaScript's `Date` keeps them: nothing to convert at the
boundary, a tenth of a microsecond of precision.
