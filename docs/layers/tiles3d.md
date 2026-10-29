# 3D Tiles

::: code-group

```ts [TypeScript]
const mesh = map.addTiles3d({ url: 'https://…/tileset.json', maxScreenSpaceError: 8 });
mesh.stats(); // { drawn, loaded, inFlight, prefetching, gpuMb, tiles }
```

```python [Python]
mesh = m.js.add_tiles3d(url="https://…/tileset.json", max_screen_space_error=8)
mesh.stats(then=print)  # { drawn, loaded, inFlight, prefetching, gpuMb, tiles }
```

:::

3D Tiles 1.0 (b3dm, and pnts point clouds) and 1.1 (glb, triangles and points), external tilesets, implicit tiling (quadtree and octree, binary or JSON subtrees,
box or region volumes), several contents per tile, compressed or not: meshopt and mesh quantization decoded in Rust,
Draco geometry and KTX2 (Basis Universal) textures decoded in workers by the official modules, loaded on first use;
KTX2 textures stay compressed on the GPU (ASTC, BC7, ETC2 or S3TC). Traversal by screen-space error, children
replacing their parent only once all are ready, downloads aborted when they leave the view, a GPU memory budget.

## Picking and properties

A 3D Tiles layer is picked like the others: `pickFeature` (or the `hoverfeature` event) gives the feature under the
point and its properties, from its tile's `EXT_mesh_features` feature IDs and `EXT_structural_metadata` property
table (3D Tiles 1.1: scalars, booleans, strings, enums), or a b3dm's `_BATCHID` and batch table (3D Tiles 1.0, its
JSON arrays). The IGN's Bâtiments 3D answer with their BD TOPO attributes:

::: code-group

```ts [TypeScript]
const buildings = map.addTiles3d({ url: 'https://…/tileset.json', geoid: true });
map.on('click', ({ point }) => {
  const hit = map.pickFeature(point, { layers: [buildings] });
  console.log(hit?.feature?.properties); // { cleabs, hauteur, nature, usage_1, nombre_d_etages, … }
});
```

```python [Python]
buildings = m.js.add_tiles3d(url="https://…/tileset.json", geoid=True)


def show(hit):
    print(((hit or {}).get("feature") or {}).get("properties"))  # { cleabs, hauteur, nature, usage_1, … }


m.on("click", lambda click: m.pick_feature(click["point"], {"layers": [buildings]}, then=show))
```

:::

`hit.feature.id` is the feature's index in its tile; a mesh without features (a photomesh) gives its tile, without
properties. See [3D Tiles features](../examples/tiles3d-features).

## Color and heights

`color` (in `addTiles3d` and `setStyle`) tints the textures of the meshes and colors the untextured ones (light grey
without it); untextured meshes are lit as the vector tiles' buildings are (their walls by the side they face, from
the north-west, their roofs by their slope), textured ones keep the light of their photos.

`facades: true` (in `addTiles3d`, or `setFacades`) gives the walls of the untextured meshes windows, as the vector
tiles' buildings have: glass by day, about one in three lit at night (`setSun`). A mesh tells no building's foot nor
top: its walls are its faces near vertical, the bays 3 metres apart along them, the floors 3.2 metres apart up from
the ellipsoid; the ground floor's shop fronts have windows too.

::: code-group

```ts [TypeScript]
map.addTiles3d(batiments3d({ facades: true }));
```

```python [Python]
m.js.add_tiles3d(m.module("isard").batiments3d(facades=True))
```

:::

### Colored by their properties

`featureColor` (in `addTiles3d` and `setStyle`) gives each feature its color from its properties: a thematic map of
the buildings by their height, their use, their age. It answers a CSS color, or undefined for the layer's `color`:

::: code-group

```ts [TypeScript]
const byHeight = (p: Record<string, unknown>) => {
  const h = Number(p.hauteur);

  return h > 30 ? '#3b528b' : h > 15 ? '#21918c' : h > 0 ? '#5ec962' : undefined;
};

const buildings = map.addTiles3d(batiments3d({ featureColor: byHeight }));
buildings.setStyle({ featureColor: undefined }); // the layer's color again
```

```python [Python]
by_height = js("""(p) => {
  const h = Number(p.hauteur);

  return h > 30 ? '#3b528b' : h > 15 ? '#21918c' : h > 0 ? '#5ec962' : undefined;
}""")

buildings = m.js.add_tiles3d(m.module("isard").batiments3d(feature_color=by_height))
buildings.set_style(feature_color=None)  # the layer's color again
```

:::

Each tile asks for its features' colors once, when it is first drawn (one call of the function per feature, the colors
kept in a small table on the GPU), and every tile asks again when `featureColor` changes: in React, keep the same
function from one render to the next (`<Layer type="tiles3d" featureColor={byHeight}>`). The shader reads a feature's
color by its integer number, exactly, whatever the GPU: no feature takes its neighbour's color. The properties are
those picking gives (a b3dm's batch table, `EXT_structural_metadata`'s property table). See
[3D Tiles features](../examples/tiles3d-features), its buildings by height.

3D Tiles are specified in heights above the ellipsoid, as the photomeshes are (over France, `terrain: 'ign'` raises
the IGN relief by the RAF20 geoid so that they sit on it). A tileset in altitudes (NGF-IGN69), as the IGN's
Bâtiments 3D, takes `geoid: true`: each tile raised by the geoid onto the relief (44 m under it in Paris without).

## Rasters draped on them

`drape` (in `addTiles3d`, or `setDrape`) lays a raster layer on the meshes, as Cesium's imagery on 3D Tiles: each point
of a face takes the raster's color where it stands, its longitude and latitude whatever its height. By default on the
faces looking up, the roofs (`faces: 'all'`: the walls too, the raster stretched down them); `opacity` times the
raster layer's. An ortho on the untextured buildings, a solar potential or a heat map on the roofs only, with
`ground: false` on the raster (its tiles load as the ground's would, drawn on the 3D layers alone):

::: code-group

```ts [TypeScript]
const ortho = map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }));
const buildings = map.addTiles3d(batiments3d({ drape: { raster: ortho } }));
buildings.setDrape(undefined); // none again
```

```python [Python]
isard = m.module("isard")
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg"))
buildings = m.js.add_tiles3d(isard.batiments3d(drape={"raster": ortho}))
buildings.set_drape(None)  # none again
```

:::

The raster's tiles are those the ground would draw (one download for the ground and the roofs). Each tile of the 3D
layer reads them through a small page table of its own, at the raster's finest level, the place of each of its points
in it worked out in double precision from the tile's anchor: an ortho's pixel lands where it belongs, under 10
centimetres off a kilometre from the anchor. An ortho that is not a true ortho (the IGN's BD ORTHO among them)
shows the tall buildings' roofs leaning away from the centre of its photos: their edges catch some of the walls and
the street.

## The engine with 3D Tiles

The 3D Tiles code is a third of the engine: maps load the engine without it, and the first 3D Tiles layer (or
[model](./models), which shares its decoders, or [point cloud](./pointclouds)) loads the full one (the layer shows once it is there, `stats()` is
undefined until then). The map then moves onto it: a
new engine on the same canvas, the camera, settings and every layer created again in it, in order, with the same
handles. That costs a download (some 446 KB gzipped, compiled off the main thread) and, once it is there, a stall
of a frame or two while the map is rebuilt (shaders, the layers' buffers, the raster tiles fetched again): the
view may hold or flash once. The rebuild runs in a task of its own, after the one that instantiated the engine.

- `tiles3d: true` loads the full engine from the start, for a map that shows 3D Tiles at once: one engine
  downloaded instead of two, no move.
- `tiles3d: 'preload'` starts on the engine without 3D Tiles and downloads and compiles the full one once the map
  is idle, without running it: the first 3D Tiles layer does not wait for the download, only for the rebuild. For a
  map that offers 3D Tiles later, on demand.
- A map that never adds a 3D Tiles layer never downloads the full engine (`false`, the default).

A failed download is reported (the console shows it as an uncaught error); the 3D Tiles layers stay empty and the
next one added tries again.

Meshes have ellipsoidal heights: over France, the IGN's relief (`terrain: 'ign'`) gets the RAF20 geoid height so
that they sit on the ground (`geoid: true` does it for another model). Without relief, the camera settles on the mesh
under its center (its lowest surface around it, the street rather than a roof): a mesh can be shown alone (`basemap: 'none'`), with no relief nor imagery to load under it.
The decoders come from gstatic.com and jsDelivr by default: `decoders` to self-host them.

::: warning Content Security Policy
The Draco and Basis modules are Emscripten scripts that the decoding worker fetches and imports as modules from
`blob:` URLs (module workers have no `importScripts`): with a CSP, Draco needs `blob:` in the worker's `script-src` and
`connect-src` to its folder (`'unsafe-eval'` only where `blob:` is refused). The Basis transcoder (KTX2 textures) needs
`'unsafe-eval'` as well: its own bindings build functions from strings.
Self-hosting them is the way to depend on no third party at run time:

```ts
await GeoMap.create(container, { decoders: { draco: '/decoders/draco/', basis: '/decoders/basis/' } });
```

Copy `draco_wasm_wrapper_gltf.js` and `draco_decoder_gltf.wasm` (from the `draco3d` package or gstatic; for Draco
point clouds, the full decoder `draco_wasm_wrapper.js` and `draco_decoder.wasm` too), and
`basis_transcoder.js` and `basis_transcoder.wasm` (from `three/examples/jsm/libs/basis/`), into those folders. A
tileset without Draco nor KTX2 loads neither.
:::

<LiveExample slug="tiles3d" height="440px" />
