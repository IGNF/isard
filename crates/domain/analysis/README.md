# isard-analysis

Computations on what the map shows, without a GPU or I/O (the domain level of `crates/`): today the wind through a
city's streets (`street_wind`), a potential flow round the buildings' footprints laid on a grid of cells. The
streets' layer that draws it is `isard-layers`' (`fields`); the computation knows nothing of tiles or of the screen.

`cargo test -p isard-analysis` runs its unit tests and its characterization (`tests/characterization.rs`, the flows
the legacy weather crate gave, `data/characterization.txt`).
