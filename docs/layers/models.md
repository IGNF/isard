# glTF models

::: code-group

```ts [TypeScript]
const turbines = map.addModels({
  url: "wind-turbine.glb", // or data: an ArrayBuffer of the file
  instances: [
    { lonLat: [2.7955, 44.183], heading: 225 },
    { lonLat: [2.798, 44.1843], heading: 225, scale: 1.1 },
  ],
});
turbines.setInstances(moved); // instances moved, added, removed: the file stays on the GPU
await map.pickFeature(point, { layers: [turbines] }); // { layer: turbines, index, feature: undefined }
```

```python [Python]
turbines = m.add_models(
    url="wind-turbine.glb",  # or data: the file's bytes
    instances=[
        {"lon_lat": [2.7955, 44.183], "heading": 225},
        {"lon_lat": [2.798, 44.1843], "heading": 225, "scale": 1.1},
    ],
)
turbines.set_instances(moved)  # instances moved, added, removed: the file stays on the GPU
m.pick_feature(point, {"layers": [turbines]}, then=print)  # { layer, index, feature: None }
```

:::

A glTF binary (`.glb`) drawn at positions: its meshes uploaded once, every instance drawn in one instanced draw per
primitive, with depth (the relief and the buildings hide them, they hide what is behind them). The file is decoded as
3D Tiles content is, by the same decoders: meshopt and mesh quantization in Rust, Draco geometry and KTX2 textures by
isard's own modules in the decoding workers (see [3D Tiles](./tiles3d#decoding-and-heights) for the decoders and the Content Security
Policy). Its scene's node transforms apply; its skins, morph targets and animations are played with `animation`
([below](#animations)).

Each instance:

|                 |                                                                                                                            |
| --------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `lonLat`        | where its origin stands                                                                                                    |
| `altitude`      | metres above the ground (the relief under it, as drawn), 0 by default; above the sea (the geoid) with `altitudeReference: 'sea'`, the ellipsoid with `'ellipsoid'` |
| `heading`       | degrees clockwise from the north of the model's front (glTF's +Z; its up is +Y)                                            |
| `pitch`, `roll` | degrees, nose up, right side down                                                                                          |
| `scale`         | 1 by default: the file's metres                                                                                            |

With a vertical exaggeration of the relief, a model's altitude above the sea or the ellipsoid is not exaggerated (the
geoid height under it is), where the altitudes of lines and volumes are exaggerated with the relief.

The instances are uploaded once (until they or the relief under them change), and the vertex shader puts each one in
its east-north-up frame relative to the camera: exact at street level, on the plane and the globe (where instances past
the horizon are left out), and a moving view costs the main thread nothing per instance. Over the relief, the ground under an instance is the
copy of the relief kept on the CPU (32 × 32 altitudes per tile): on steep slopes a small model may stand a little in or
above the ground drawn; a finer relief (its `maxZoom`) makes it closer.

Textured surfaces are drawn unlit, as the 3D Tiles are, their texture times their material's base color factor; a
texture repeats, mirrors or clamps past its edges as its sampler says (`wrapS`, `wrapT`);
surfaces without texture take that base color, lit from above so that their shape reads. `setGlow({ from, color })` lights
at night the part of the model from `from` metres above its foot (a street lamp's head); `setGlow(undefined)` turns it off.

Like the 3D Tiles, models are decoded in the decoding workers (see [3D Tiles](./tiles3d#decoding-and-heights)): the
layer shows once its file is there. A file that cannot be loaded is reported in the console and the layer stays empty.

<LiveExample slug="models" height="480px" />

## Along paths

An instance with a `path` moves along it at the map's time ([Time](../guide/time)): its points (longitude, latitude,
an altitude) and the times it passes them, in increasing order; it waits at its first point before them and stays at
its last after. Its heading is the bearing of the segment it is on, plus its own `heading` (a model whose front is not
glTF's +Z), turned smoothly at each point. The engine keeps the paths and places the instances at each change of the
time: one call a frame while the clock runs, whatever their number.

::: code-group

```ts [TypeScript]
const trucks = map.addModels({
  url: "truck.glb",
  instances: [
    {
      path: {
        points: [
          [2.295, 48.873],
          [2.296, 48.874],
        ],
        times: [0, 60_000],
      },
    },
  ],
});

map.play({ range: [0, 60_000] });
map.follow(trucks, 0, { zoom: 18, pitch: 60 }); // the camera behind it as it drives; `map.follow()` stops
trucks.getInstancePosition(0); // where it stands now: its lonLat, altitude and heading
```

```python [Python]
m.add_models(url="truck.glb", instances=[{"path": {"points": [[2.295, 48.873], [2.296, 48.874]], "times": [0, 60_000]}}])
m.play(range=[0, 60_000])
```

:::

A moving instance is picked as a standing one (`hit.index`). `map.follow(layer, index, { zoom, pitch, turn })` keeps
it in the center at each change of the map's time, the camera turned with it from behind (`turn: false`: its bearing
kept). [Example](../examples/model-paths).

## Animations

`animation` plays a clip of the model's animations (glTF `animations`): its nodes moved (a truck's wheels), its
skins bending its meshes (a walker's steps) and its morph targets' weights (a face's expressions, a shape that
swells: the vertices blended again as the weights change), every instance at the same point of the clip. A model
without animations is drawn at its targets' weights at rest (the mesh's `weights`).

|         |                                                                                                                                                                                             |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `clip`  | the clip, by its name in the file (default its first)                                                                                                                                       |
| `speed` | seconds of the clip a second (default 1; 0 holds it)                                                                                                                                        |
| `clock` | at the map's time rather than the page's: played and stopped with its clock, `speed` seconds of the clip a second of the map (wheels turning as fast as the instances go along their paths) |

::: code-group

```ts [TypeScript]
const walkers = map.addModels({
  url: "walker.glb",
  instances,
  animation: { clip: "Walk", clock: true },
});

walkers.setAnimation(undefined); // at rest
```

```python [Python]
m.add_models(url="walker.glb", instances=instances, animation={"clip": "Walk", "clock": True})
```

:::

The file's nodes are kept as a tree beside its meshes, each vertex bound to the matrices of its skin's joints (or of
its node alone); the engine poses them at the clip's time, only when it changes, and the vertex shader moves the
vertices: an animated model costs a palette of matrices a frame (up to 256 joints and animated nodes, a model past them
drawn at rest), not its vertices. Translations, rotations and scales are played (step, linear and cubic spline keys),
and the morph targets' weights. The animations are decoded with the model, by the decoding workers or, in a map
without workers (`workers: false`), by the page itself.

## Rasters draped on them

`drape` (in `addModels`, or `setDrape`) lays a raster layer on the models, as on [3D
Tiles](./tiles3d#rasters-draped-on-them) and [buildings](./buildings#rasters-draped-on-the-roofs): each point of a face
takes the raster's color where it stands, its longitude and latitude whatever its height. By default on the faces
looking up, a city model's roofs (`faces: 'all'`: the walls too, the raster stretched down them); `opacity` times the
raster layer's. With `ground: false` on the raster, its tiles load as the ground's would, drawn on the models alone.

::: code-group

```ts [TypeScript]
const ortho = map.addRaster(
  geoplateformeWmts("ORTHOIMAGERY.ORTHOPHOTOS", {
    format: "image/jpeg",
    ground: false,
  }),
);
const city = map.addModels({
  url: "city.glb",
  instances: [{ lonLat: [2.3376, 48.8606] }],
  drape: { raster: ortho },
});
city.setDrape({ raster: ortho, faces: "all" }); // the walls too
```

```python [Python]
isard = m.module("isard")
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg", ground=False))
city = m.add_models(url="city.glb", instances=[{"lon_lat": [2.3376, 48.8606]}], drape={"raster": ortho})
city.set_drape(None)  # none again
```

:::

The layer reads the raster's tiles through a page table of its own over its instances' footprint (each one's farthest
vertex from its foot, times its scale), at the raster's finest level there: instances spread over a region share a
coarser level than those of a city block. Without a drape, it costs nothing.

Examples: [An ortho on the roofs](../examples/ortho-roofs) (3D Tiles), [An ortho on the city's
roofs](../examples/ortho-city) (a vector basemap's buildings), [A BIM building](../examples/bim) (a glTF model).

## COLLADA and BIM models

COLLADA (`.dae`), the format BIM and CAD tools export (SketchUp, Revit and ArchiCAD through their exporters,
Blender), is read by the models layer itself, as a glTF binary is (`format: 'collada'`):

::: code-group

```ts [TypeScript]
map.addModels({ url: "building.dae", format: "collada", instances: [{ lonLat: [4.2165, 44.844], heading: 36 }] });
```

```python [Python]
m.add_models(url="building.dae", format="collada", instances=[{"lon_lat": [4.2165, 44.844], "heading": 36}])
```

:::

Its meshes (triangles, polylists, polygons) where its scene's nodes put them (matrices, translations, rotations,
scales, instanced nodes), in metres (its `unit`) and turned from its up axis (`Z_UP` for most BIM exports) to glTF's;
its materials' diffuse colors, transparencies and textures, fetched next to the document. Lights, cameras, animations
and skins are left out. The document is read in Rust (`isard_graphic_engine::formats::collada`) off the page's
thread, in the decoding workers by the COLLADA module (`isard_collada_bg.wasm`, loaded with the first COLLADA
model, while the document downloads; it downloads the textures and decodes their images there too; natively on a
thread), as the glTF files are. Its bytes given as `data` are read the same, its textures then
given by `images`, their bytes by their paths as the document writes them:

```ts
map.addModels({
  data: await (await fetch("building.dae")).arrayBuffer(),
  format: "collada",
  images: { "textures/brick.png": await (await fetch("brick.png")).arrayBuffer() },
});
```

The [A BIM building](../examples/bim) example drapes the orthophotos on its building.

<LiveExample slug="bim" height="480px" />

## IFC models

IFC, the BIM tools' own format (Revit, ArchiCAD, Tekla, Allplan, Bonsai…), is a model format of `addModels` like the
others: `format: 'ifc'`. Its geometry is meshed by [web-ifc](https://github.com/ThatOpen/engine_web-ifc) (ThatOpen,
MPL-2.0) in the decoding workers, the rest (storeys, elements, properties, place) read by isard in Rust (the IFC
module, `isard_ifc_bg.wasm`, loaded with the first IFC model). The model is one layer, handed to the map storey by
storey from the lowest up (the first storey drawn while the others are meshed); each element is a feature of it, picked
and highlighted as such. Its properties are read when it is picked (`pickFeature`), from the file the worker keeps open
until the layer is removed; `getIfc()` gives the place, the storeys and each element's class, name and storey.

```ts
const house = map.addModels({ url: "house.ifc", format: "ifc" }); // where its file places it

house.setStoreys(1); // the storeys up to the second shown, those above neither drawn nor picked; undefined: all

map.on("click", async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: [house] }); // hit.index: the element under the point
  if (!hit) return;
  house.setHighlight({ feature: hit.index }); // tinted amber, `setHighlight(undefined)` clears it
  // hit.feature.properties: { class: 'IfcWall', name, storey, "Pset_WallCommon": { … }, … }
});

await map.whenIdle();
house.getIfc(); // { place, storeys: [{ name, elevation, elements }], elements: [{ class, name, storey, properties }] }
```

**Storeys.** `getIfc().storeys` come from the lowest up, with their elements' indices, those outside any storey (the
site's terrain) in one of their own first. `setStoreys(i)` shows the storeys up to the `i`-th: a cutaway, with no new
meshing; a whole model hidden is `setInstances([])`.

**Where it stands.** Without `instances`, the model stands where its file places it: `getIfc().place` gives the
position of its origin, its height above the sea and the heading of its north. From its `IfcMapConversion` when its
projected CRS is one isard knows (the UTM zones, Lambert-93, the CC zones, or one named by `registerCrs`): exact, the
conversion's rotation and scale applied (the project's unit, millimetres or feet, taken into account) and the grid's
convergence added to the heading (`from: 'map'`). Else from its `IfcSite`'s latitude and longitude, turned by its true
north (`from: 'site'`: as precise as the file's site, often approximate). The property sets an IFC2X3 file holds its
conversion in (`ePSet_MapConversion`), `IfcMapConversionScaled` and `IfcRigidOperation` are not read. It stands on the ground; with
`altitudeReference: 'sea'`, at the place's elevation: several files of one project placed this way fit together (see
the [georeferenced BIM scene](../examples/ifc-scene)). With `instances` given, they put it where they say, as for any
model. A file that does not say where it stands is drawn nowhere without them.

**Properties.** An element's `properties` hold its attributes, the property and quantity sets of its type
(`IfcRelDefinesByType`) and its own, which replace the type's of the same names. Single values and quantities are read; a
bounded, enumerated, list or table value is there as null.

**web-ifc** (some 6 MB of script and 1.6 MB of WebAssembly) is fetched on the first IFC model from jsDelivr;
`webIfc: '/libs/web-ifc/'` in `addModels` takes it from a folder of yours (its `web-ifc-api.js` and `web-ifc.wasm`), the
worker importing it from a `blob:` URL (`worker-src blob:` under a Content Security Policy). The elements' properties
are read with the file, all at once, and kept with the layer. IFC files are read on the web only for now: a native
`addModels` refuses them (web-ifc is a JavaScript library).

A model with features, as an IFC model's elements are (`_BATCHID` or `EXT_mesh_features`), is picked by feature: the
hit's `index` is the feature under the point, not the instance; `setHighlight({ feature: index, color })` tints it.

<LiveExample slug="ifc" height="520px" />

<LiveExample slug="ifc-scene" height="520px" />

## A section box

`map.setClipVolume` cuts the 3D layers by a volume, a box, a cylinder or a prism standing on a polygon: the models,
the 3D Tiles, the extrusions and the point clouds (the ground and the flat layers stay whole). What lies inside it is
cut by default, all around it staying: a cutaway into a building (its roof and upper storeys taken away, the plan of a
storey seen from above), or into the ground to show what lies under it; `cut: 'outside'` cuts what lies outside it
instead, a BIM viewer's section box. The faces the cut opens are filled with `sectionColor` (plaster by default, `null`
to leave them open): a closed mesh (a wall, a slab) shows its section as on a plan. The frame, the sun's shadows and
the picking are cut alike: what is cut casts no shadow and cannot be clicked.

```ts
// Every volume: its foot's altitude, metres above the ground or the sea (`altitudeReference: 'sea'`), its height
const common = {
  altitude: place.elevation - 2.05,
  altitudeReference: "sea",
  height: 6,
  handles: true,
} as const;

map.setClipVolume({
  shape: "box",
  position: place.lonLat,
  width: 16,
  length: 20,
  heading: place.heading,
  ...common,
});
map.setClipVolume({
  shape: "cylinder",
  position: place.lonLat,
  radius: 9,
  ...common,
});
map.setClipVolume({
  shape: "polygon",
  polygon: outline,
  cut: "outside",
  ...common,
}); // 3 to 16 [lon, lat]
map.on("clipvolume", (volume) => save(volume)); // each change of its handles
map.setClipVolume(undefined); // the layers whole again
```

With `handles`, discs over the map size the volume, on each of a box's faces, on a cylinder's rim, on each of a
polygon's vertices (dragged on the ground), on its top and its bottom; the one at its middle moves it.

The volume is tested on the GPU for every pixel of the layers (every point of a point cloud), in the local frame of the
view: the same few instructions whatever its size, a polygon's sixteen vertices at most, nothing to cut on the CPU. A
map without a volume pays nothing for it: the layers' pipelines that cut are compiled the first time one is set (their
`discard` would cost the GPU its hidden surface removal in every frame). A face seen from behind through the cut is
taken for the inside of a closed mesh; an open mesh (a photomesh's surface, a single wall face) shows its back filled
the same way.

<LiveExample slug="section-box" height="560px" />

For a scene of your own (three.js, animated objects, your shaders), see [custom layers](./custom).
