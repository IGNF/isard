# isard-tess

> **The tessellation module** (`isard_tess_bg.wasm`): `isard_core::mesh::vector_tiles` exported for the basemap workers, so
> that the main thread only uploads geometry.

When the page draws vector tiles as geometry (`vectorTiles().vectors()`), each tile goes through the workers:

```mermaid
flowchart LR
  tile["vector tile (MVT)"] --> worker
  subgraph worker["basemap worker"]
    cut["cut into polygons and lines"] --> tess["isard-tess<br/>fills triangulated (and their prisms over the relief)<br/>lines cut into pieces<br/>buildings extruded"]
  end
  worker -->|"setVectorTileMesh"| engine["engine (main thread)<br/>uploads only"]
```

When the module is missing, the engine runs the same code itself (`setVectorTile`): the two paths cannot drift apart.

The workers load it with the first tile drawn as geometry. `scripts/build.ts` builds it, and `scripts/size.ts`
budgets its gzipped size.
