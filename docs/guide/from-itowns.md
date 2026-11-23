# Coming from iTowns

isard and iTowns draw the same kind of scene, often from the same data: the Géoplateforme's orthophotos and relief,
3D Tiles, the LiDAR HD, street-level photos. Their models differ: iTowns is a three.js scene that an application
builds from views, sources and layers and extends with its own three.js objects; isard is a map with an API in the
manner of MapLibre (`map.addX(options)` returns a handle), its engine in Rust and WebAssembly drawing through WebGPU,
or WebGL2 where a browser has no WebGPU. This page maps one onto the other, and says what isard does not do yet.

## The view

| iTowns | isard |
|---|---|
| `new GlobeView(div, placement)` | `await GeoMap.create(div, { center, zoom, pitch, bearing, projection: 'globe' })` |
| `new PlanarView(div, extent)` in a UTM zone (the overseas territories) | `GeoMap.create(div, { projection: 'EPSG:5490' })`: flat in the Antilles' UTM 20 N (French Guiana, Réunion, Mayotte, any UTM zone) ([projections](./projections#a-flat-view-in-a-utm-zone)) |
| `new PlanarView(div, extent)` in Lambert-93 | `GeoMap.create(div, { projection: 'EPSG:2154' })`: the view flat in Lambert-93 (or a CC zone), with the Lambert-93 mode: `addCrsGrid`, `CoordinatesControl`, the compass to its north, coordinates searched, `map.projected` ([Working in Lambert-93](./lambert93)) |
| `THREE.OrthographicCamera` on a view | `orthographic: true`, `map.setOrthographic(on)` ([the camera](./concepts#the-camera)) |
| `placement: { coord, range, tilt, heading }` | `{ center, zoom, pitch, bearing }`; or `fitBounds(box)` |
| `view.controls.lookAtCoordinate(…)`, `CameraUtils.animateCameraToLookAtTarget` | `setCamera`, `easeTo`, `flyTo` |
| iTowns' post-processing (`EffectComposer` passes) | `map.addEffect({ wgsl })`: your passes over the frame, its depth read ([effects](../layers/custom#effects-over-the-frame)) |
| `view.notifyChange()` | nothing to call: the map draws when something changed; `map.requestRender()` for a page's own animation |
| `GLOBE_VIEW_EVENTS.GLOBE_INITIALIZED` | `GeoMap.create` resolves once the map is ready; `map.on('idle', …)` once everything in view is drawn ([events](./events)) |
| `FirstPersonControls`, `StreetControls` | `setFirstPerson`, the panoramas' street view ([street view](./streetview)) |
| `GlobeControls`, `PlanarControls` options (`enableRotation`, `zoomFactor`…) | `gestures: { dragRotate, scrollZoom, rotateSpeed, zoomSpeed, … }`, `map.setGestures` ([gestures](./events#gestures)) |
| `FlyControls` | `setFirstPerson`, then the keys: W, A, S, D (Z, Q, S, D on AZERTY), E and Q up and down, Shift faster (`flySpeed`) |

## Sources and layers

An iTowns source and its layer are one call in isard, the source's settings among the layer's options.

| iTowns | isard |
|---|---|
| `WMTSSource` + `ColorLayer` | `map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS'))`, or `addRaster({ url, … })` for any WMTS, TMS or XYZ ([rasters](../layers/rasters)) |
| `WMSSource` | `addRaster(geoplateformeWms(layers))`, or a URL with `{bbox}` |
| `ElevationLayer` (WMTS, BIL) | `terrain: { model: 'ign' }` or `setTerrain(…)`: the RGE ALTI, Terrarium, a WMS, a COG ([basemaps](./basemaps)) |
| `VectorTilesSource` | `basemap` with a MapLibre style, `vectorTiles({ style })` |
| `FileSource` + GeoJSON / KML / GPX / Shapefile / CSV parser, `FeatureGeometryLayer` | `addLines`, `addFills`, `addCircles`, `addExtrusions` with GeoJSON; `parseKml`, `parseGpx`, `loadShapefile`, `parseCsv` (`isard/formats`) |
| `WFSSource` | `map.followWfs(layer, { typeName })` (tile by tile as the view moves, any WFS 2.0), `geoplateformeWfs(typeName, box)` (one area), `ogcFeatures(url, collection, …)` |
| `C3DTilesLayer`, `OGC3DTilesLayer` | `addTiles3d({ url, maxScreenSpaceError })` ([3D Tiles](../layers/tiles3d)) |
| `CopcLayer` | `addPointCloud({ url })`, the LiDAR HD's tiles by `lidarHd()` ([point clouds](../layers/pointclouds)) |
| `EntwinePointTileLayer` | `addPointCloud({ url: '…/ept.json' })` ([EPT](../layers/pointclouds#ept)) |
| `Potree2Layer` | `addPointCloud({ url: '…/metadata.json' })` ([Potree](../layers/pointclouds#potree)) |
| `PotreeLayer` | `addPointCloud({ url: '…/cloud.js' })` ([Potree](../layers/pointclouds#potree)) |
| `OrientedImageLayer` | `addPanoramas({ url, orientationsUrl, calibrationUrl })`: iTowns' calibration format is read |
| `LabelLayer` | `addSymbols` (collisions on the GPU), or HTML through `Marker` and `Popup` |
| COLLADA, glTF in the three.js scene | `addModels` (glTF, instanced), `loadCollada` |
| `view.addLayer(layer)`, `view.removeLayer(id)` | the handle `addX` returns: `remove()`, `setStyle`, `moveBefore` |

## Picking and events

| iTowns | isard |
|---|---|
| `view.pickObjectsAt(event, radius, layers)` | `map.pick(point, radius, layers)`, `pickFeature(point, { layers })` |
| `view.getPickingPositionFromDepth(…)` | `map.pickSurface(point)`, `surfaceAt(lonLat)`, `elevationAt(lonLat)` |
| DOM events on `view.domElement` | `map.on('click' \| 'hover' \| 'move' \| …, listener)`, the pointer's with `point` and `lonLat` |

## Your own three.js objects

In iTowns the scene is three.js: an application adds meshes to `view.scene` and writes its own materials and shaders.
isard's scene is not a three.js scene. What takes its place:

- **Data it draws itself**: models (`addModels`, glTF, many instances, moving along paths), extrusions, 3D Tiles, a
  ground shader of your own WGSL (`addGround`) cover most of what applications added as three.js objects, picked and
  hidden by the relief like the rest.
- **A three.js scene** (`addThreeLayer` from `isard/three`, [three.js](../layers/custom#three-js)): your meshes in a
  `Scene` laid out in metres around an anchor (z up), drawn at the layer's place with the map's camera, hidden by the
  relief and the buildings, picked by `map.pick` as the map's own features (the hit's `object`: three's
  `Intersection`). On WebGPU and on the WebGL2 fallback.
- **A shader layer** (`addShaderLayer`, [shader layers](../layers/shader)): your geometry and WGSL drawn by the map,
  on WebGPU and on the WebGL2 fallback alike, solid (shadows) and picked, `isard_clip` placing it in metres.
- **A custom layer** (`addCustomLayer`, [custom layers](../layers/custom)): your own drawing, raw WebGPU on the map's
  `GPUDevice` or your own WebGL in a canvas, with `frame.matrixAt(lonLat)` to place it exactly.

A `ShaderMaterial` moves over as it is with three's WebGL renderer (`renderer: 'webgl'`, on WebGPU too); with three's
WebGPU renderer it is to be written in TSL. An iTowns mesh tinted by its height:

```ts
import { addThreeLayer } from 'isard/three';
import { Mesh, PlaneGeometry, Scene, ShaderMaterial } from 'three';

// iTowns: view.scene.add(mesh), the mesh in the view's coordinates (EPSG:4978 or the planar view's CRS)
// isard: the mesh in metres around an anchor, x east, y north, z up
const scene = new Scene();
const mesh = new Mesh(
  new PlaneGeometry(400, 400, 64, 64),
  new ShaderMaterial({
    vertexShader: `varying float h;
      void main() {
        h = sin(position.x / 40.0) * cos(position.y / 40.0);
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position.xy, 30.0 + 20.0 * h, 1.0);
      }`,
    fragmentShader: `varying float h;
      void main() { gl_FragColor = vec4(mix(vec3(0.1, 0.4, 0.9), vec3(0.9, 0.3, 0.1), h * 0.5 + 0.5), 1.0); }`,
  }),
);
scene.add(mesh);
addThreeLayer(map, { scene, anchor: [2.4225, 48.8452], renderer: 'webgl' });
```

The depth is drawn in a second pass with a material of its own: what the vertex shader moves is hidden at its geometry's
place (here a flat plane at the anchor's altitude), not where it is drawn. Displace the geometry itself when what it
hides matters.

The other way round, isard's scene drawn by another engine (a three.js host, as iTowns would be), is a draft for now:
[the host contract](../contribute/host-contract).

## Browsers

iTowns draws through WebGL2 everywhere. isard draws through WebGPU (Chrome and Edge, Safari 26, Firefox on Windows), and
through its WebGL2 fallback elsewhere, Firefox on Linux among them: the same layers, slower; shader layers on both, custom
layers there through their own WebGL (`renderCanvas`, `isard/three`) ([devices](./devices)).

## Not in isard yet

- A flat view in a projected CRS other than Lambert-93, the CC zones and the UTM zones (iTowns' `PlanarView` in any
  CRS).
- WebXR ([roadmap](./roadmap)).

## In isard, not in iTowns

Analyses (viewshed, a radar's coverage, lines of sight, flood, profile, measure), MapLibre styles in 3D, Gaussian
splats, networks, wind and flows, videos and photos thrown onto the scene, IFC, a clipping volume, a GPU memory
budget, and the same API in React, a web component, a notebook (Python) and React Native.
