# isard-tess

The tessellation module (`isard_tess_bg.wasm`): `geo::mesh::vector_tiles` exported for the basemap workers. When the page
draws vector tiles as geometry (`vectorTiles().vectors()`), the workers cut each tile into polygons and lines, then run
this module on them: the fills triangulated (with their prisms over the relief), the lines cut into pieces, the
buildings extruded. The main thread only uploads what comes out (`setVectorTileMesh`).

It is the same code the engine runs when the module is missing (`setVectorTile`): the two paths cannot drift apart.
Loaded by the workers with the first tile of geometry; built by `scripts/build.ts`, its gzipped size budgeted in
`scripts/size.ts`.
