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
| `new PlanarView(div, extent)` in Lambert-93 | `GeoMap.create(div, { projection: 'mercator' })`: the view is Web Mercator; data in Lambert-93 is read and reprojected ([projections](./projections)), the view is not drawn in it |
| `placement: { coord, range, tilt, heading }` | `{ center, zoom, pitch, bearing }`; or `fitBounds(box)` |
| `view.controls.lookAtCoordinate(…)`, `CameraUtils.animateCameraToLookAtTarget` | `setCamera`, `easeTo`, `flyTo` |
| `view.notifyChange()` | nothing to call: the map draws when something changed; `map.requestRender()` for a page's own animation |
| `GLOBE_VIEW_EVENTS.GLOBE_INITIALIZED` | `GeoMap.create` resolves once the map is ready; `map.on('idle', …)` once everything in view is drawn ([events](./events)) |
| `FirstPersonControls`, `StreetControls` | `setFirstPerson`, the panoramas' street view ([street view](./streetview)) |

## Sources and layers

An iTowns source and its layer are one call in isard, the source's settings among the layer's options.

| iTowns | isard |
|---|---|
| `WMTSSource` + `ColorLayer` | `map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS'))`, or `addRaster({ url, … })` for any WMTS, TMS or XYZ ([rasters](../layers/rasters)) |
| `WMSSource` | `addRaster(geoplateformeWms(layers))`, or a URL with `{bbox}` |
| `ElevationLayer` (WMTS, BIL) | `terrain: { model: 'ign' }` or `setTerrain(…)`: the RGE ALTI, Terrarium, a WMS, a COG ([basemaps](./basemaps)) |
| `VectorTilesSource` | `basemap` with a MapLibre style, `vectorTiles({ style })` |
| `FileSource` + GeoJSON / KML / GPX parser, `FeatureGeometryLayer` | `addLines`, `addFills`, `addCircles`, `addExtrusions` with GeoJSON; `parseKml`, `parseGpx` (`isard/formats`) |
| `WFSSource` | `geoplateformeWfs(typeName, box)` (the Géoplateforme, one area), `ogcFeatures(url, collection, …)` |
| `C3DTilesLayer`, `OGC3DTilesLayer` | `addTiles3d({ url, maxScreenSpaceError })` ([3D Tiles](../layers/tiles3d)) |
| `CopcLayer` | `addPointCloud({ url })`, the LiDAR HD's tiles by `lidarHd()` ([point clouds](../layers/pointclouds)) |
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
- **A custom layer** (`addCustomLayer`, [custom layers](../layers/custom)): your drawing on the map's `GPUDevice`, raw
  WebGPU or three.js's WebGPU renderer, with `frame.matrixAt(lonLat)` to place it exactly. three.js materials in GLSL
  (`ShaderMaterial`, `onBeforeCompile`) are to be written in TSL or WGSL. On a browser without WebGPU, custom layers
  are not drawn ([#254](https://github.com/IGNF/isard/issues/254)).

## Browsers

iTowns draws through WebGL2 everywhere. isard draws through WebGPU (Chrome and Edge, Safari 26, Firefox on Windows), and
through its WebGL2 fallback elsewhere, Firefox on Linux among them: the same layers, slower, without custom
layers ([devices](./devices)).

## Not in isard yet

- A view drawn in Lambert-93 (iTowns' `PlanarView` in any CRS).
- Potree (1.x, 2.0) and EPT point clouds: converted to COPC (PDAL, untwine), they are read.
- 3D Tiles' `i3dm` and `cmpt` contents.
- WFS loaded tile by tile as the view moves; Shapefile and CSV files.
- WebXR, custom camera controls, a free flight on the keyboard, an orthographic camera, composable post-processing
  ([roadmap](./roadmap)).

## In isard, not in iTowns

Analyses (viewshed, a radar's coverage, lines of sight, flood, profile, measure), MapLibre styles in 3D, Gaussian
splats, networks, wind and flows, videos and photos thrown onto the scene, IFC, a clipping volume, a GPU memory
budget, and the same API in React, a web component, a notebook (Python) and React Native.
