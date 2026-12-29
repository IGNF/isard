# 3D Tiles

::: code-group

```ts [TypeScript]
const mesh = map.addTiles3d({
  url: "https://…/tileset.json",
  maxScreenSpaceError: 8,
});
mesh.stats(); // { drawn, loaded, inFlight, prefetching, gpuMb, tiles, splats }
map.fitBounds(await mesh.bounds(), { pitch: 55 }); // framed, once its tileset is read
```

```python [Python]
mesh = m.js.add_tiles3d(url="https://…/tileset.json", max_screen_space_error=8)
mesh.stats(then=print)  # { drawn, loaded, inFlight, prefetching, gpuMb, tiles, splats }
```

:::

3D Tiles 1.0 (b3dm; i3dm, a model repeated at its instances, east-north-up or by their normals, scaled, each picked
as its feature; cmpt, its tiles drawn together; and pnts point clouds: positions plain or quantized, RGB, RGBA, RGB565
or one color, normals plain or oct-encoded, Draco-compressed with `3DTILES_draco_point_compression`, drawn in their
colors, lit by their normals, `pointSize` wide) and 1.1 (glb, triangles, points and [Gaussian
splats](#gaussian-splats)), external tilesets, tiles drawn only from inside their `viewerRequestVolume`, implicit tiling
(quadtree and octree, box or region volumes, binary subtrees, and JSON ones whose availability is constant), of several contents in a tile the first one isard
reads, compressed or not: meshopt and mesh quantization decoded in Rust, Draco geometry and KTX2 (Basis Universal)
textures decoded in workers by isard's own modules (the same Rust decoders natively: `draco-core`, `basisu`), loaded on
first use; KTX2 textures stay compressed on the GPU (ASTC, BC7, ETC2 or S3TC). An opaque JPEG or PNG texture (a
photomesh's) whose sides are multiples of 4 is compressed in the workers too, with its mipmaps, in BC1 or else ETC1 (as
ETC2 RGB), where the GPU has one of them: an eighth of its memory in RGBA8 (Strasbourg's photomesh in 151 MB of GPU
memory in place of 713), a slight loss (some 40 dB); `compressTextures: false` keeps them as decoded. Traversal by
screen-space error, children replacing their parent only once all are ready (with `loading: 'smooth'`, the two levels
cross-faded over 200 ms, dithered: no pop as the camera moves in or out), downloads aborted when they leave the view,
the meshes kept within the map's GPU memory budget ([`memory`](../guide/devices#gpu-memory)), shared with the other
layers' tiles.

## Picking and properties

A 3D Tiles layer is picked like the others: `pickFeature` (or the `hoverfeature` event) gives the feature under the
point and its properties, from its tile's `EXT_mesh_features` feature IDs and `EXT_structural_metadata` property
table (3D Tiles 1.1: scalars, booleans, strings, enums), or a b3dm's `_BATCHID` or an i3dm's `BATCH_ID` and batch table (3D Tiles 1.0, its
JSON arrays). An integer is a number, in every tile: past 2^53 (`INT64`, `UINT64`), JavaScript's nearest, so that two
identifiers that long may read the same. Write such identifiers as `STRING` properties. The IGN's Bâtiments 3D answer with their BD TOPO attributes:

::: code-group

```ts [TypeScript]
const buildings = map.addTiles3d({
  url: "https://…/tileset.json",
  geoid: true,
});
map.on("click", async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: [buildings] });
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
the north-west, their roofs by their slope), textured ones keep the light of their photos. The base color of a glTF material without a texture is not read: such a
mesh takes `color`.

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

  return h > 30
    ? "#3b528b"
    : h > 15
      ? "#21918c"
      : h > 0
        ? "#5ec962"
        : undefined;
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

Each tile asks for its features' colors once, in the frame it is first drawn in, never shown a frame in the layer's
color (one call of the function per feature, the colors kept in a small table on the GPU), and every tile asks again
when `featureColor` changes, over a few frames, its old colors kept meanwhile: in React, keep the same function from
one render to the next (`<Layer type="tiles3d" featureColor={byHeight}>`). With `time`, a tile asks again too when the
map's time crosses a date of its features. The shader reads a feature's color by its integer number, exactly, whatever
the GPU: no feature takes its neighbour's color. The properties are those picking gives (a b3dm's batch table,
`EXT_structural_metadata`'s property table). See [3D Tiles features](../examples/tiles3d-features), its buildings by
height, and [Bâtiments 3D by an attribute](../examples/batiments-3d-theme), the IGN's buildings by use, height or age
(`bun run feature-colors` checks it steady, frame by frame).

`time` (in `addTiles3d` and `setStyle`, `{ start, end }`: the properties holding the dates a feature stands from and
until) shows the features standing at the map's time only (`setTime`, `play`): the buildings of a city as it grew.

3D Tiles are specified in heights above the ellipsoid, as the photomeshes are (over France, `terrain: 'ign'` raises
the IGN relief by the French geoid so that they sit on it). A tileset in altitudes (NGF-IGN69), as the IGN's
Bâtiments 3D, takes `geoid: true`: each tile raised by the geoid onto the relief (44 m under it in Paris without).

## Finding a feature in them

An application listing objects (a simulation's buildings, a table of pipes) brings one into view and shows it in its
3D Tiles: its box framed, the tiles over it loaded to their finest level, the feature found by its ID.

- `map.fitBounds(box, options)` frames a box on the ground (`[west, south, east, north]`), or in space
  (`{ bounds, bottom, top }`, metres above the ellipsoid: a building from its ground to its roof, a pipe underground),
  all of it within the canvas less `padding`, at the `pitch` and `bearing` given; an ease, a flight with `fly`.
- `layer.bounds()` gives the box of its root tile once its tileset is read (about the root's bounding sphere), as
  `fitBounds` takes it: a tileset of any URL framed. It is rejected after its `timeout` (30 s), a tileset that cannot
  be read; the [3D Tiles example](../examples/tiles3d) shows one of any URL that way (`?url=`).
- `layer.refine(box)` loads the tiles meeting a box to their finest level, before the others, whether it is in view
  yet or not (the camera on its way finds them ready); resolved once they are all there, rejected past `timeout`. The
  box stays so until another one, or `refine(undefined)`.
- `layer.find(matches)` gives the first feature of the tiles drawn whose properties `matches` takes, the finest tiles
  first; `featureColor` then colors it.

::: code-group

```ts [TypeScript]
// The BD TOPO's altitudes (NGF-IGN69) raised by the geoid: heights above the ellipsoid
const lift = map.geoidHeight([lon, lat]);
const box = {
  bounds: [west, south, east, north],
  bottom: ground + lift,
  top: roof + lift,
};
const isIt = (p: Record<string, unknown>) => p.cleabs === cleabs;

map.fitBounds(box, { pitch: 55, padding: 80, fly: true });
await buildings.refine(box);
buildings.setStyle({ featureColor: (p) => (isIt(p) ? "#ff5a1f" : undefined) });
buildings.find(isIt); // its properties and its index in its tile, or undefined
```

```python [Python]
box = {"bounds": [west, south, east, north], "bottom": js(f"{ground} + map.geoidHeight([{lon}, {lat}])"),
       "top": js(f"{roof} + map.geoidHeight([{lon}, {lat}])")}
m.fit_bounds(box, pitch=55, padding=80, fly=True)
buildings.refine(box)  # the calls run in order, each awaited
buildings.set_style(feature_color=js(f"(p) => (p.cleabs === '{cleabs}' ? '#ff5a1f' : undefined)"))
```

:::

See [Find a building](../examples/find-building): the tallest buildings around the Opéra, found in the BD TOPO, then in
Bâtiments 3D.

## Rasters draped on them

`drape` (in `addTiles3d`, or `setDrape`) lays a raster layer on the meshes, as Cesium's imagery on 3D Tiles: each point
of a face takes the raster's color where it stands, its longitude and latitude whatever its height. By default on the
faces looking up, the roofs (`faces: 'all'`: the walls too, the raster stretched down them); `opacity` times the
raster layer's. An ortho on the untextured buildings, a solar potential or a heat map on the roofs only, with
`ground: false` on the raster (its tiles load as the ground's would, drawn on the 3D layers alone):

::: code-group

```ts [TypeScript]
const ortho = map.addRaster(
  geoplateformeWmts("ORTHOIMAGERY.ORTHOPHOTOS", { format: "image/jpeg" }),
);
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

Examples: [An ortho on the roofs](../examples/ortho-roofs) (3D Tiles), [An ortho on the city's
roofs](../examples/ortho-city) (a vector basemap's buildings), [A BIM building](../examples/bim) (a glTF model).

## Gaussian splats

A tileset of Gaussian splats (glTF `KHR_gaussian_splatting`, its splats in accessors or compressed in SPZ,
`KHR_gaussian_splatting_compression_spz_2`) is read as any other: `addTiles3d({ url })`.

```ts
const scene = map.addTiles3d({ url: "https://…/splats/tileset.json" });
scene.stats().splats; // splats drawn in the last frame
```

Each splat is a small translucent ellipsoid: its center, its 3D covariance (its scale and rotation through the glTF
nodes and the tile's transform), its color of degree 0 and its opacity. The decoding workers inflate the SPZ streams
(the browser's gzip) and decode them in the 3D Tiles module; the GPU holds two texels a splat. Each tile's splats are
drawn back to front, sorted again when the view turns by more than a degree (moving along the same direction keeps
their order, by a compute pass), the tiles farthest first; each splat is projected on the screen as an ellipse (its covariance by the derivative of the
projection, on the plane as on the globe), its Gaussian blended over the meshes, points and ground drawn before it,
which hide it where they are nearer. A compute pass projects each splat once a frame. While the camera moves, a layer of splats is refined to twice
its `maxScreenSpaceError` (about half as many splats), its full detail back once the camera stops. `opacity` fades
the layer.

Not yet: the spherical harmonics of higher degrees (the colors that change with the direction they are seen from), a
sort across tiles (each tile's splats are sorted, not two tiles' splats among each other), picking.

<LiveExample slug="splats" height="440px" />

### A file of splats

A scene captured in a file of its own, outside any tileset, its splats in its own axes: `addSplats` places it on the
globe by hand, at a position, turned and scaled, and draws it as the splats of 3D Tiles are. It reads SOG
(versions 2 and 3, PlayCanvas's compressed splats, as `splat-transform` writes them: a zip of lossless WebP images), in
the decoding workers by a module of its own (`isard_sog_bg.wasm`, some 155 KB gzipped, loaded with the first SOG file
only). The higher degrees of its spherical harmonics are left out, and an opacity above 1 (version 3's, for splats merged
from several) is drawn as 1.

```ts
const scene = map.addSplats({
  url: "https://…/scene.sog",
  position: [2.3424, 48.8865, 130], // longitude, latitude, height over the ellipsoid (metres)
  heading: 20, // its x axis turned clockwise from the east
  scale: 20, // metres a unit of the scene
  up: "-y", // its up axis: 'y' (PlayCanvas's), '-y' (the 3DGS trainers', COLMAP's), 'z'
});
```

The file is drawn whole, every splat every frame: fine for a scene of a few hundred thousand. A capture of millions
is cut first into 3D Tiles with its levels of detail, then drawn as any tileset, the detail the view needs only:

```sh
bun run splats:tiles scene.sog out/ --position 2.3424,48.8865,130 --heading 20 --scale 20 --up -y
```

`isard splat-tiles` (`apps/tools/src/splat_tiles.rs`) cuts the scene's own box as an octree: a node of more than
65 536 splats (`--leaf`) holds a level of detail, its splats merged cell by cell (each cell's splats one Gaussian of
their weighed center, covariance and color, its opacity covering as much), its eight children replacing it; its
background (the splats far outside its box, a capture's sky) a tile of its own over it. Each tile is a glb of
`KHR_gaussian_splatting` compressed in SPZ, the placement in the root's transform. A capture of 10 million splats
(137 MB of SOG) makes 770 tiles (248 MB) in about 12 seconds, and draws at 60 frames a second on an Apple M5 where
the whole file draws at 5.

Each tile's splats are sorted back to front on the GPU (a counting sort of their depths in a compute pass)
and projected once a frame, then drawn into a target of their own, single-sampled (the frame's four samples would
blend each of their pixels four times), hidden by the scene's depth, and laid over the frame. A layer of splats keeps
to a budget (3 million a frame): past it, its tiles are refined less, until it is under it again.

## Decoding and heights

The engine draws 3D Tiles from the start: their loading (fetched, selected, uploaded) is `isard-layers`'
(`isard_layers::city::tiles3d::layer`), the same for every backend, in a browser and natively. The first layer starts the decoding
workers, which load the 3D Tiles module (`isard_tiles3d_bg.wasm`) with its first tile; the layer shows its tiles as
they are decoded. Splats need
the workers (`workers: false` decodes no SPZ).

Meshes have ellipsoidal heights: over France, the IGN's relief (`terrain: 'ign'`) gets the French geoid height so
that they sit on the ground (`geoid: true` does it for another model). Without relief, the camera settles on the mesh
under its center (its lowest surface around it, the street rather than a roof): a mesh can be shown alone (`basemap: 'none'`), with no relief nor imagery to load under it.
The Draco and KTX2 decoders are isard's own WebAssembly modules (`isard_draco_bg.wasm`, `isard_ktx2_bg.wasm`), served
with the package beside the 3D Tiles module and loaded by the workers with the first tile that needs one: no
third-party request, nothing more in a Content Security Policy than `'wasm-unsafe-eval'`. A tileset without Draco nor
KTX2 loads neither. They are the decoders of the native engine too: a tile shows the same in both.

<LiveExample slug="tiles3d" height="440px" />
