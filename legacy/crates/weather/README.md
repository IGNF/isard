# isard-weather

> **The particles of the flow layers** (wind maps, currents), carried by a field of velocities. No GPU, no I/O.
> Frozen legacy: slice 22 moved its GRIB2 and NetCDF readers to `isard-layers` (`fields`, the grids in
> `isard-data::grids`) and the street wind to `isard-analysis`; the particles go to `isard-graphic-engine` next.

```sh
cargo test -p isard-weather     # the field's unit test; tests/characterization.rs: the particles stepped
```
