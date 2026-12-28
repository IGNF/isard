# Getting started

## Install

::: code-group

```sh [npm]
npm install isard
```

```sh [bun]
bun add isard
```

```sh [yarn]
yarn add isard
```

```sh [pnpm]
pnpm add isard
```

:::

The package is ES modules with their types (your bundler keeps what you use), the engine
(`isard_webgpu_bg.wasm`, some 830 KB gzipped, through WebGPU, 3D Tiles included), modules each loaded with the first
data that needs it (`isard_tiles3d_bg.wasm`, 99 KB, a 3D tile's content decoded for the GPU, with `isard_draco_bg.wasm` and
`isard_ktx2_bg.wasm` decoding Draco geometry and transcoding KTX2 images, loaded with the first of them;
`isard_points_bg.wasm`, 84 KB, the LAZ decoder of point clouds, and `isard_potree_bg.wasm` for Potree's Brotli nodes;
`isard_sog_bg.wasm` for SOG splats; `isard_collada_bg.wasm` for COLLADA models; `isard_vector_tiles_bg.wasm`, 56 KB, the vector tiles read and those drawn as geometry; `isard_archives_bg.wasm`
for the tiles of PMTiles archives and MBTiles files; `isard_nitf_bg.wasm` for NITF files;
`isard_grid_bg.wasm`, 70 KB, GRIB2 and NetCDF files, with the first file `map.readGrids` reads or the first streets'
wind; `isard_coordinate_grids_bg.wasm`, the MGRS grid and the CRS grids, with the first `addMgrsGrid` or `addCrsGrid`; `isard_report_bg.wasm`, the reading of a `map.report()`, with the first one) and one worker, `decoder.worker.js`, which prepares the vector tiles, 3D Tiles, models and point clouds. It draws through WebGPU, which every current browser gives on most computers
([WebGPU on the computers](./devices#webgpu-on-the-computers)).

## A first map

```html
<div id="map" style="position: absolute; inset: 0"></div>
```

```ts
import { GeoMap } from 'isard';

const map = await GeoMap.create(document.getElementById('map')!, {
  center: [2.4246, 48.8457], // longitude, latitude
  zoom: 14,
});
```

In a notebook, the same map in Python ([Python](../python/)):

```python
from isard_map import Map

m = Map(center=(2.4246, 48.8457), zoom=14)
m
```

The basemap is OpenFreeMap's Positron by default (OpenStreetMap data, worldwide, no key); `basemap` picks another
([basemaps](./basemaps)), and the attribution control credits the data shown.

The whole map can also be given at once, its layers and controls with it, in one object or a JSON file:
[A map in one object](./map-description), and the example [A map in JSON](../examples/map-description).

`GeoMap.create` loads the engine once per page (it is compiled once), creates a canvas filling the container and
returns the map. The engine draws through WebGPU; 3D Tiles, models and point clouds are in it from the start. The
computers must have WebGPU: Chrome on Linux needs Vulkan turned on
([WebGPU on the computers](./devices#webgpu-on-the-computers)). Where the browser gives no WebGPU, `GeoMap.create`
rejects with an error that says so.

Nothing more is needed: the map follows the container's size, and drag,
wheel, double click, right drag (turn and tilt) and two-finger gestures move the camera. A right drag turns around what
it grabbed, a roof or a mesh as the relief, which stays under the pointer (`gestures: { rotateAroundPointer: false }`:
around the screen center). Each gesture is turned on or off, its speed set, with `gestures` (`map.setGestures`):
[Events and picking](./events#gestures).

## With a bundler

By default the engine, the modules and the workers are looked up next to the module (`new URL('./isard_webgpu_bg.wasm',
import.meta.url)`). A bundler that moves files around needs to be told where they are. With Vite, the plugin does it:

```ts [vite.config.ts]
import isard from 'isard/vite';

export default defineConfig({ plugins: [isard()] });
```

In development it keeps the package out of Vite's dependency pre-bundling (its files are found next to it, linked
outside the project too); in a build it copies its files (the engine `isard_webgpu_bg.wasm`, the modules `isard_points_bg.wasm`, `isard_potree_bg.wasm`, `isard_tiles3d_bg.wasm`, `isard_sog_bg.wasm`,
`isard_vector_tiles_bg.wasm`, `isard_archives_bg.wasm`, `isard_nitf_bg.wasm`, `isard_grid_bg.wasm` and the worker
`decoder.worker.js`) to `dist/isard/` and tells the maps of the page (`isard({ folder })` for another folder).

Elsewhere, serve those files from one folder and give it:

```ts
const map = await GeoMap.create(container, { assetsUrl: '/static/isard/' });
```

Each file also has its own option (`webgpuWasmUrl`, `pointsWasmUrl`, `tiles3dWasmUrl`, `vectorTilesWasmUrl`, `gridWasmUrl`,
`workerUrl`), which wins over `assetsUrl`.

## In React

`isard/react` gives the map, its layers, markers, popups and panels as components:

```tsx
import { IsardMap, Layer, Marker, Popup } from 'isard/react';

<IsardMap preset="ign-3d" center={[2.3499, 48.8566]} zoom={15} style={{ height: 480 }}>
  <Layer type="lines" data={routes} color="#0057b8" width={3} />
  <Marker lonLat={[2.3499, 48.853]}>
    <Popup offset={[0, -34]}>Notre-Dame</Popup>
  </Marker>
</IsardMap>
```

See [React](../react/).

## As an HTML element

`isard/element` gives the map as an element, `<isard-map>`, for a plain page, Angular or Vue: its options as
attributes, its events as DOM events, its map as `element.map`:

```html
<isard-map center="2.3499,48.853" zoom="15" basemap="ign-plan-grey" style="height: 480px"></isard-map>
```

See [A web component](./web-component).

## Next

- [Concepts](./concepts): the camera, frames on demand, the order of layers.
- [Layers](../layers/): what can be drawn.
- [Examples](../examples/): live, with their code.
