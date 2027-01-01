# Layers

| Layer | Method | For |
|---|---|---|
| [Lines, circles, fills](./features) | `addLines`, `addCircles`, `addFills` | GeoJSON or a GeoArrow table: outlines, routes, stations, areas, veils |
| [Labels](./labels) | `addSymbols` | text at points, along lines, in polygons |
| [Networks](./networks) | `addNetwork` | millions of edges colored by a value per node: travel times, flows |
| [Buildings](./buildings) | `addExtrusions` | polygons raised into blocks, colored by values or by a network |
| [Military symbols](./military) | `addMilitarySymbols`, `addTacticalGraphics` (`isard/military`) | units as their APP-6 / MIL-STD-2525 symbols, the graphics of a plan |
| [Volumes](./volumes) | `addVolumes` | airspace, corridors, range rings: between a floor and a ceiling over the ground or the sea |
| [Ground shaders](./ground) | `addGround` | your WGSL over the ground: water depth, heat maps |
| [Shader layers](./shader) | `addShaderLayer` | your geometry and WGSL, in a page and natively alike: solid, picked |
| [Rasters](./rasters) | `addRaster` | XYZ / WMTS tiles, or tiles drawn by your code |
| [3D Tiles](./tiles3d) | `addTiles3d` | photomeshes, city models |
| [glTF models](./models) | `addModels` | a glTF model at many positions: wind turbines, vehicles, street furniture |
| [Point clouds](./pointclouds) | `addPointCloud` | LiDAR in COPC (IGN's LiDAR HD, a survey cut in files, a VPC), EPT, Potree, 3D Tiles points |
| [Flows](./flows) | `addFlow` | particles carried by a wind or a current, animated: wind maps |
| [Custom layers](./custom) | `addCustomLayer` | your WebGPU or WebGL code, or a three.js scene (`isard/three`), in the map's frame and depth |

Every `add…` returns a handle: `layer.setStyle(…)`, `layer.setVisible(b)`, `layer.moveBefore(other)`,
`layer.remove()`, and what is specific to the layer (`setValues`, `setData`…). Each takes `before` to go under
another layer. `await layer.ready` resolves once the map has drawn it, what it shows in view loaded.

A hidden layer (`setVisible(false)`, or the option `visible: false`) is not drawn, not picked and asks for no new tile;
the requests under way end, and what it holds is kept, so that it is back at once. What reads it has nothing meanwhile: a
raster layer draped on buildings, or whose data mask another one. The questions waiting for its tiles (a 3D Tiles
layer's `bounds()`) wait until it is shown.

## From a configuration

`map.add({ type, ...options })` takes a layer as an application's configuration describes it, the options of its
`add…` method:

::: code-group

```ts [TypeScript]
const layers = [
  { type: 'raster', url: 'https://…/{z}/{x}/{y}.png' },
  { type: 'tiles3d', url: 'https://…/tileset.json', color: '#d9c9a8' },
  { type: 'lines', data: routes, color: '#0057b8', width: 3 },
] satisfies LayerSpec[];
for (const spec of layers) map.add(spec);
```

```python [Python]
layers = [
    {"type": "raster", "url": "https://…/{z}/{x}/{y}.png"},
    {"type": "tiles3d", "url": "https://…/tileset.json", "color": "#d9c9a8"},
    {"type": "lines", "data": routes, "color": "#0057b8", "width": 3},
]
for spec in layers:
    m.add(**spec)
```

:::

The types: `lines`, `circles`, `fills`, `volumes`, `symbols`, `extrusions`, `raster`, `ground`, `shader`, `network`,
`tiles3d`, `pointcloud`, `models`, `trees` (`map.addTrees`), `flow`, `streetWind`, `splats` (`map.addSplats`).

## Comparing two layers: swipe

::: code-group

```ts [TypeScript]
map.setSwipe({ position: 400, layers: [old] }); // `old` left of x = 400 CSS pixels only
map.setSwipe({ position: 400, layers: [buildings], side: 'right' });
map.setSwipe(undefined);
```

```python [Python]
m.set_swipe(position=400, layers=[old])  # `old` left of x = 400 CSS pixels only
buildings = m.js.add_extrusions(data=communes)  # the layer itself: `m.add_extrusions` returns its id
m.set_swipe(position=400, layers=[buildings], side="right")
m.set_swipe(None)
```

:::

The layers given show on one side of a vertical line only, the layers beneath them on the other side: two states of
a place, two basemaps. Rasters are cut in the ground's pass, the other layers by a scissor; set it again as the line
moves (a slider, a drag). See [Swipe](../examples/swipe).

Two meshes of the same place (two years of a photomesh) are drawn one over the other: give the second as `other`, shown
on the other side of the line only, so that each shows on its side and they never mix:

::: code-group

```ts [TypeScript]
map.setSwipe({ position: 400, layers: [mesh2018], other: [mesh2022] });
```

```python [Python]
mesh_2018 = m.js.add_tiles3d(url=url_2018)  # the layers themselves, not their ids
mesh_2022 = m.js.add_tiles3d(url=url_2022)
m.set_swipe(position=400, layers=[mesh_2018], other=[mesh_2022])
```

:::

See [Swipe on a mesh](../examples/swipe-mesh).
