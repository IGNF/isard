# isard-analysis

Computations on what the map shows and the draws of their results, without a GPU or I/O (the domain level of `crates/`):

- `street_wind`: the wind through a city's streets, a potential flow round the buildings' footprints laid on a grid
  of cells. The streets' layer that draws it is `isard-layers`' (`fields`); the computation knows nothing of tiles or
  of the screen.
- `visibility`: the clipping volume cutting the 3D layers (`clip`: the page's object read and placed, then put in a
  view's frame for the shaders), the lines of sight (`sight`: the narrow view from a point to another, the first
  surface along it) and the viewshed (`viewshed`: its observers, the relief's tiles round them). Their public API is
  declared in `visibility/api.rs`. `visibility::probe` measures by drawing: the solid scene seen from a point, one probe
  at a time, read back a frame or two later. `viewshed::drawn` and `sight::drawn` keep what the page set and prepare
  its draws, the same for every backend.

`cargo test -p isard-analysis` runs its unit tests and its characterization (`tests/characterization.rs`, the flows
the legacy weather crate gave, `data/characterization.txt`).
