# API

Everything is typed: the declarations ship with the package, under `strict` and `exactOptionalPropertyTypes`. This
page is an overview; the [reference](/reference/) lists every class, option and type, generated from those
declarations.

## Entry points

| Import | |
|---|---|
| `isard` | `GeoMap`, the layers' handles, markers, popups, panels, controls, and everything below |
| `isard/react` | `IsardMap`, `Layer`, `VectorTiles` (`Geometry`, `Trees`, `Lamps`, `Furniture`, `Extrusions`, `Labels`), `VectorGeometry`, `CustomLayer`, `Marker`, `Popup`, `Panel`, `Control`, `Viewshed`, `Swipe`, `useMap`, `useMapEvent`, `useVectorTiles` ([React](./react/)) |
| `isard/element` | `defineIsardMap`, `IsardMapElement`, `IsardMapEventMap`: the map as an HTML element, `<isard-map>`, its options as attributes and its events as DOM events ([A web component](./guide/web-component)) |
| `isard/three` | `addThreeLayer`, `ThreeLayer`, `ThreeLayerOptions`: a three.js scene in the map, on WebGPU and on the WebGL2 fallback, three.js a peer dependency ([three.js](./layers/custom#three-js)) |
| `isard/military` | `addMilitarySymbols`, `tacticalGraphic`, `tacticalKind`, `mergeTactical`, `addTacticalGraphics`: points drawn as their APP-6 / MIL-STD-2525 symbols (milsymbol, the application's, handed over), the lines and areas of a plan from their codes, in letters (2525C) or digits (2525D, APP-6D) ([Military symbols](./layers/military)) |
| `isard/vite` | the Vite plugin serving the engines and workers ([with a bundler](./guide/getting-started#with-a-bundler)) |
| `isard/formats` | `parseKml`, `parseGpx`, `parseKlv`, `parseTopoJson`, `loadShapefile`, `parseShapefile`, `parseCsv`, `parseWktGeometry`, `crsOfWkt`, `loadCollada`, `parseCollada`, `colladaImages`, `loadIfc` |
| `isard/projections` | `getCrs`, `registerCrs`, `lambertConformalConic`, `transverseMercator`, `reproject`, `wmtsGrid`, `parseWmtsGrid`, `parseTileMatrixSet`, the `Crs` and `TileGrid` types |
| `isard/geoplateforme` | `geoplateformeWmts`, `geoplateformeWms`, `geoplateformeWfs`, `geoplateformeGeocode`, `lambert93Grid`, `IGN_ATTRIBUTION` |

The helpers of `isard/formats`, `isard/projections` and `isard/geoplateforme` are also exported by `isard` itself.

## `GeoMap.create(container, options)`

| Option | Default | |
|---|---|---|
| `preset` | none | `'ign'`, `'ign-3d'`, `'ign-ortho-3d'`: the IGN's data in a word, the other options over it ([IGN data](./guide/geoplateforme#in-a-word)) |
| `body` | `'earth'` | `'moon'`, `'mars'`, or `{ radius, flattening, atmosphere, color, relief }` ([other bodies](./guide/basemaps#the-moon-mars-and-other-bodies)) |
| `center`, `zoom`, `pitch`, `bearing` | Saint-Mandé, 13, 0, 0 | the camera, MapLibre's conventions |
| `projection` | `'globe'` | or `'mercator'` |
| `basemap` | `'osm-positron'` | `'osm-liberty'`, `'osm-bright'`, `'osm-dark'`, `'ign-plan-grey'`, `'ign-plan'`, `'ign-plan-grey-vector'`, `'ign-plan-vector'`, `'ign-ortho'`, `'none'` ([basemaps](./guide/basemaps)) |
| `hillshade` | 0 | opacity of the IGN hillshade (France), 0 for none |
| `terrain` | off | `true` (the worldwide Terrain Tiles; NASA's on the Moon and Mars), `'ign'` (France) or `{ model, url, encoding, crs, sources, exaggeration, maxZoom, geoid }` (`url`: tiles, a WMS, an image service or a COG; `sources`: several composed) ([relief](./guide/basemaps#relief)) |
| `atmosphere` | none | sky and ground fog: `{ skyColor, horizonColor, fogColor, skyHorizonBlend, horizonFogBlend, fogGroundBlend }` |
| `sky` | true | stars and halo around the globe |
| `background` | `#f2f2f0` | behind the map |
| `minZoom`, `maxZoom`, `maxPitch` | 0, 22, 70 | `maxPitch` up to 85 |
| `collisions` | `{ ground: true, buildings: false, clearance: 2 }` | the eye kept `clearance` metres above the relief and, with `buildings`, before what stands between it and the point it looks at ([the camera](./guide/concepts#the-camera)) |
| `loading` | `'immediate'` | `'smooth'`: fewer downloads during flights, fade-in (the rasters' tiles, the 3D Tiles' changes of level) |
| `targetFrameRate` | the display's rate | the frames a second drawn at most, as Cesium's: 30 halves the GPU's work of a map that keeps moving ([performance](./guide/performance#frame-rate)) |
| `interactive` | true | mouse, touch and keyboard controls |
| `keyboard` | true | arrows, `+`, `-`, `0` once the map has the focus ([keys](./guide/events#keyboard)) |
| `ariaLabel` | `'Map'` | accessible name of the map |
| `attributionControl` | true | the credits of the data shown; `false`, or `{ compact, customAttribution }` |
| `layers` | none | the layers added once the map is made, in order, each as `map.add` takes it: `{ type: 'raster', url }`, `{ type: 'lines', data, color }`… ([a map in one object](./guide/map-description)) |
| `controls` | none | the controls in its corners, each by its type: `{ type: 'navigation', position, …options }`, `'scale'`, `'search'`, `'coordinates'`, `'minimap'`, `'time'`, `'attribution'` (in place of `attributionControl`'s) |
| `assetsUrl` | next to the module | the folder isard's files are served from (`isard/vite` sets it: [with a bundler](./guide/getting-started#with-a-bundler)) |
| `webgpuWasmUrl`, `webgl2WasmUrl`, `pointsWasmUrl`, `tiles3dWasmUrl`, `tessWasmUrl`, `gridWasmUrl`, `workerUrl`, `basemapWorkerUrl` | next to the module | each file on its own, over `assetsUrl`: the engine through WebGPU or its WebGL2 fallback; the point cloud, 3D Tiles, tessellation and grid modules of the workers |
| `workers` | cores - 1 (1 to 4) | 3D Tiles decoding workers, `false` for the main thread (the PNG relief and the reprojected rasters too) |
| `basemapTileSize` | 512 | texture size of the vector basemap's tiles; 256: a quarter of the work and memory, lines a little softer |
| `decoders`, `glyphs` | official builds, OpenFreeMap's fonts | to self-host them |

## Camera

| Method | |
|---|---|
| `getCamera()`, `setCamera(camera)` | `{ center, zoom, pitch, bearing }` |
| `easeTo(camera, ms \| { duration, easing })` | ease-out by default |
| `flyTo(camera, { duration, curve, speed, easing })` | van Wijk and Nuij's path, as MapLibre |
| `fitBounds(box, { padding, pitch, bearing, maxZoom, fly, duration })` | frames a box on the ground (`[west, south, east, north]`) or in space (`{ bounds, bottom, top }`, metres above the ellipsoid), all of it in view ([finding a feature](./layers/tiles3d#finding-a-feature-in-them)) |
| `geoidHeight([lon, lat])` | the French geoid's height above the ellipsoid (mainland and overseas, 0 away from France; [the geoid](./guide/basemaps#the-french-geoid)): an altitude (NGF-IGN69) to a height above the ellipsoid |
| `getBounds()` | `[west, south, east, north]` of the ground in view |
| `setMinZoom(z)`, `setMaxZoom(z)`, `setMaxPitch(p)` | |
| `setCollisions({ ground, buildings, clearance })` | what the camera does not go through: the relief, the buildings, `clearance` metres from the eye (`{}` for the defaults) |
| `project(lonLat, height)`, `unproject(point)` | CSS pixels ↔ degrees, on the relief (or `height` metres above it) |
| `enterXR(mode, { center, altitude, scale, heading, lift, teleport, onSelect, surface })`, `GeoMap.xrSupported(mode)` | an immersive session (WebXR, `'immersive-vr'`, `'immersive-ar'`), through the WebGL2 fallback (`renderer: 'webgl2'`), the map laid on a real surface in AR, the controllers' rays to teleport and select (the feature pointed at), their grips to drag, scale and turn the map: `setPlacement`, `getPlacement`, `end`, `ended` ([immersive views](./guide/xr)) |
| `addEffect({ wgsl, depth, ids, order, values })` | an effect over the frame in WGSL, drawn over the whole frame in its order: `setValues`, `setEnabled`, `remove` ([effects](./layers/custom#effects-over-the-frame)) |
| `projected(point, crs)` | easting and northing under a screen point: in the map's conic projection (`'EPSG:2154'`), else Web Mercator's, or in `crs` |
| `setFirstPerson({ lonLat, height, bearing, pitch, fov })`, `firstPerson` | an eye at street level, the drag turning it; undefined to turn around a point again ([street level](./guide/streetview#the-street-level-view)) |
| `metersPerPixel(point)`, `elevationAt(lonLat)` | metres per CSS pixel at a screen point (a scale bar); the relief's altitude at a position |
| `setGestures(gestures)`, `getGestures()` | the camera's gestures on or off and their speeds (`Gestures`: `dragPan`, `dragRotate`, `rotateAroundPointer`, `scrollZoom`, `doubleClickZoom`, `touch`, `keyboard`, `inertia`, `zoomSpeed`, `rotateSpeed`, `flySpeed`), the others kept; `gestures` among the map's options ([gestures](./guide/events#gestures)) |
| `setProjection(p)`, `setLoading(mode)`, `setBackground(color)`, `setSky(b)` | |

## Basemap and relief

| Method | |
|---|---|
| `setBasemap(basemap, hillshade)` | under the other layers |
| `setTerrain(terrain)` | `true`, `'ign'`, `false` or its options |
| `setAtmosphere(options)` | undefined to remove it |
| `vectorTiles({ style, workers, workerUrl, attribution })` (the map's workers, shared) | `.raster({ layers, extraLayers, size, opacity, minZoom, maxZoom, before })`, `.vectors({ layers, streets, roofs, facades, drape, buildings3d })` (the style as geometry; a raster draped on its buildings' roofs; 3D Tiles buildings in place of its own where they cover), `.extrusions(options)`, `.trees(options)`, `.streetWind({ wind, size, cell, height })`, `.labels({ layers, maxTiles })`, `.ready`, `.remove()` (removes its layers) |

`OPENFREEMAP_STYLES` (`positron`, `liberty`, `bright`, `dark`, `fiord`) and `PLAN_STYLES` (`standard`, `grey`) are the URLs of the
styles the basemaps use, for `vectorTiles({ style })`.

## Layers

| Method | Returns | Main methods of the handle |
|---|---|---|
| `addLines(options)` | `LineLayer` | `setData`, `setStyle`, `setValues`, `setFilter`, `featureAt`, `toGeoJson`; `data` GeoJSON or a GeoArrow table ([GeoArrow tables](./layers/features#geoarrow-tables)); `altitudeReference` (`'ground'`, `'sea'`): lines in space, each point at its third coordinate ([lines in space](./layers/features#lines-in-space)) |
| `addCircles(options)` | `CircleLayer` | the same |
| `addFills(options)` | `FillLayer` | the same |
| `addSymbols(options)` | `SymbolLayer` | `setData`, `setStyle`, `setFilter` |
| `addVolumes(options)` | `VolumeLayer` | `at([lon, lat, altitude])`, `along(track)`: the volumes holding a point, the stretches of a track in each ([Volumes](./layers/volumes)); `flightLevel(fl)`, `rangeRings(center, radii)` |
| `addExtrusions(options)` | `ExtrusionLayer` | `setData`, `setTile`, `removeTile`, `setValues`, `linkNetwork`, `setAnchors`, `setDrape` (a raster on the roofs, [Buildings](./layers/buildings#rasters-draped-on-the-roofs)) |
| `addNetwork(options)` | `NetworkLayer` | `setValues`, `setCosts`, `setEdgeWidths`, `setStyle`, `stats` |
| `addGround(options)` | `GroundLayer` | `setTexture`, `updateTexture`, `setUniform`, `setBounds` |
| `addShaderLayer(options)` | `ShaderLayer` | your geometry drawn with your WGSL, on WebGPU and the WebGL2 fallback: `setAttribute`, `setIndices`, `setCounts`, `setAnchor`, `setUniform`, `setTexture`, `updateTexture`, `setVisible` ([shader layers](./layers/shader)) |
| `addNitf({ url, images, opacity, attribution })` | `Promise<RasterLayer[]>` | a NITF 2.1 file's images placed by their corners: uncompressed, JPEG blocks, CADRG and CIB frames (vector quantization) ([NITF](./layers/rasters#nitf-cadrg-and-cib)) |
| `addGeoPackage({ url, tables, opacity, attribution })` | `Promise<RasterLayer[]>` | a GeoPackage's tile tables, each reprojected from its grid and CRS; its features through `openGeoPackage(url).features(table)` ([GeoPackage](./layers/rasters#geopackage)) |
| `addMbtiles({ url, kind, style, opacity, size, attribution })` | `Promise<RasterLayer \| VectorTiles>` | an MBTiles file (SQLite) read in place by range requests: raster, or vector with `style`; `addRaster({ url: 'mbtiles://…' })` and `mbtiles://` style sources too ([MBTiles](./layers/rasters#mbtiles)) |
| `addPmtiles({ url, kind, style, opacity, size, attribution })` | `Promise<RasterLayer \| VectorTiles>` | a PMTiles archive read by range requests: raster, or vector with `style` (default `basicStyle` of its layers); `addRaster({ url: 'pmtiles://…' })` and `pmtiles://` style sources too ([PMTiles](./layers/rasters#pmtiles)) |
| `addRaster(options)` | `RasterLayer` | `setStyle({ opacity, saturation })`, `setMask(mask)`; options `time` (`{ times, format }`: `{time}` in `url` the time it shows, [Time](./guide/time)), `mask` (`{ polygons, outside }`: within polygons only, or outside them, [within an area](./layers/rasters#within-an-area)), `url` (tiles, or a Cloud-Optimized GeoTIFF `.tif` with `ramp` and `crs`: [COG](./layers/rasters#cloud-optimized-geotiff)), `grid` (`'mercator'`, `'equirectangular'`, or a `TileGrid` in another CRS: tile matrices or a WMS's `{bbox}`, reprojected by the map's workers, see [projections](./guide/projections)), `minZoom`, `maxZoom`, `size`, `loader` (the page draws each tile), `blankTiles` (the server's images for no data, counted as no tile: [blank tiles](./layers/rasters#blank-tiles)), `attribution` (credited while shown); `geoplateformeWmts`, `geoplateformeWms` give the options of the Géoplateforme's layers ([IGN data](./guide/geoplateforme)) |
| `addTiles3d({ url, maxScreenSpaceError, opacity, color, featureColor, geoid, drape, compressTextures })` | `Tiles3dLayer` | meshes, points and Gaussian splats ([splats](./layers/tiles3d#gaussian-splats)); `setStyle`, `setDrape`, `stats`, `bounds()` (its root's box, to frame it), `refine(box)` (its finest tiles over a box), `find(matches)` (a feature by its properties); features picked with their properties, `color` tinting the layer, `featureColor` each feature's color from its properties, `geoid` for altitudes, `compressTextures: false` its textures kept as decoded (compressed for the GPU by default) ([3D Tiles](./layers/tiles3d)) |
| `addPanoramas({ url, orientationsUrl, calibrationUrl, crs, geoid, backgroundDistance })`, `addPanoramas({ photos })` | `Promise<Panoramas>` | `show`, `hide`, `nearest`, `enter`, `go`, `exit`: oriented street-level images (a vehicle's calibrated cameras, or 360° photos: `panoramaxSequence`, `panoramaxPanoramas`) projected onto the scene, a walk from one to the next ([panoramas](./guide/streetview)) |
| `addPointCloud({ url, files, minZoom, maxFiles, format, colorBy, pointSize, pointBudget, edl, classifications, crs })` | `PointCloudLayer` | `setStyle`, `stats`, `info`; a COPC file (range requests), many (`files`: a survey cut in tiles, opened as the camera moves; or a Virtual Point Cloud listing them, `.vpc`) or 3D Tiles points, points picked with their attributes ([point clouds](./layers/pointclouds)) |
| `addFlow({ field \| fields, time, colors, width, speed, density, particles, trail, playing })` | `FlowLayer` | `play`, `pause`, `step`, `setField`, `setFields`, `setTime`, `setStyle`; particles carried by a wind or a current, animated, a model's hours mixed at a time ([flows](./layers/flows), and below) |
| `addPhoto({ url \| data, lonLat, heading, projection, fov, span, height, distance })` | `Promise<ModelLayer>` | a photo standing where it was taken, facing its way: flat on a frame across its field of view, a 360° one (`'equirectangular'`) on a band round its camera; `panoramaxPicture(id)`, `panoramaxPhoto` give Panoramax's ([Panoramax](./guide/streetview#panoramax)) |
| `addModels({ url \| data, instances, altitudeReference, drape })` | `ModelLayer` | `setInstances`, `position(index)` (where an instance stands now), `setGlow`, `setHighlight` (a feature tinted: an IFC element), `setDrape` (a raster on its faces, [models](./layers/models#rasters-draped-on-them)); instances `{ lonLat, path, altitude, heading, pitch, roll, scale }` (`path`: moving along it at the map's time, [along paths](./layers/models#along-paths)), picked by index ([models](./layers/models)) |
| `addCrsGrid({ crs, spacing, color, width, opacity, labels })` | `CrsGrid` | a projected CRS's grid over the map, Lambert-93's kilometric grid by default ([Working in Lambert-93](./guide/lambert93)) |
| `gridNorth(crs, lonLat)` | number | the bearing that puts a CRS's grid north up (its meridian convergence) |
| `addMgrsGrid({ color, width, opacity, labels })` | `MgrsGrid` | the MGRS grid: zones and bands, 100 km squares named, 10 km and 1 km lines ([MGRS and UTM](./guide/mgrs)) |
| `toMgrs(lonLat, precision)`, `fromMgrs(text)` | string, `{ lonLat, precision }` | a position in MGRS (`31U DQ 48252 11954`) and back, to the middle of the square it names |
| `toUtm(lonLat, zone?)`, `fromUtm(utm)`, `utmZone(lonLat)` | `Utm`, `LonLat`, number | a position in UTM (zone, hemisphere, easting, northing) and back |
| `followWfs(layer, { typeName, zoom, url, count, srsName, params, kept })` | `FollowedWfs` | a WFS followed as the camera moves: the features of the tiles in view requested and handed to `layer` ([a WFS followed](./layers/features#a-wfs-followed)) |
| `addCustomLayer({ renderingMode, onAdd, render, renderCanvas, onRemove }, { before })` | `CustomLayer` | your drawing in every frame: WebGPU into the layer's targets on the map's `GPUDevice` (`render`), or your own WebGL in a canvas the map copies (`renderCanvas`, the WebGL2 fallback too); `frame.matrixAt(lonLat, altitude)` its matrices ([custom layers](./layers/custom)) |

Every handle: `setVisible(b)` (feature layers), `moveBefore(layer)`, `remove()`, `ready` (resolves once drawn).
Every `add…` takes `before`; `add({ type, ...options })` takes any of them from a configuration ([from a
configuration](./layers/#from-a-configuration)); `load(spec)` (a Promise) takes a description as JSON holds it too: a
feature layer's `data` as a GeoJSON file's URL, downloaded first, and the layers read from a file or a server
(`{ type: 'pmtiles', url }`, `'mbtiles'`, `'geopackage'`, `'nitf'`, `'photo'`) ([a map in one
object](./guide/map-description#as-json)). The feature layers' styles and `filter` take MapLibre expressions as well
as functions ([expressions](./layers/features#styles-as-expressions)). `toSpec()` gives the map's description back
(JSON when what was given is), `setSpec(description)` brings the map to another one, only what changed applied
([save and open again](./guide/map-description#save-and-open-again)).

| | |
|---|---|
| `setSwipe({ position, layers, side })` | `layers` shown on one side of a vertical line only, the layers beneath on the other ([swipe](./layers/#comparing-two-layers-swipe)) |
| `setViewshed({ position: [lon, lat], height, range } \| options[])` | what can be seen from observers, tinted ([viewshed](./examples/viewshed)), the relief (`terrain`), buildings, 3D Tiles and models hiding what lies behind them: on a map without any, the whole range is seen; with `altitude`, their coverage at that altitude: where an aircraft is seen ([a radar's coverage](./examples/coverage)); with `volume`, the space they cover drawn in 3D, masked by the relief |
| `lineOfSight({ from, to })` | whether a point sees another: `visible`, the first `obstacle` in the way, the relief's `profile` under the line; resolves a frame or two later ([lines of sight](./examples/line-of-sight)) |
| `addLineOfSight({ from, to, visibleColor, hiddenColor, width })` | a `LineOfSight` drawn, green up to what stands in the way, red past it, measured again as the tiles arrive: `measure`, `setEnds`, `remove` ([lines of sight](./examples/line-of-sight)) |
| `addProjectedImage({ image, camera, opacity })` | a photo thrown onto the scene from the camera that took it, hidden where it does not see; resolves once read: `setCamera`, `setOpacity`, `remove` ([photos](./guide/video#photos)) |
| `addVideo({ video, camera \| corners \| klv, opacity })` | a video thrown onto the scene from the camera that filmed it, hidden where it does not see, from each frame's camera of its KLV metadata (a drone's), or laid on a quad in space: `setCamera`, `setCorners`, `setOpacity`, `remove` ([videos in the scene](./guide/video)) |
| `setClipVolume({ shape, position, width, length, heading, radius, polygon, altitude, altitudeReference, height, cut, sectionColor, handles })`, `getClipVolume()` | the 3D layers cut by a box, a cylinder or a prism on a polygon, inside it or outside it, the sections filled; its handles size and move it, the `'clipvolume'` event ([section box](./layers/models#a-section-box)) |
| `renderer` | `'webgpu'`, or `'webgl2'`: a browser without WebGPU, or a device WebGPU kept losing ([devices](./guide/devices#a-gpu-device-lost)) |
| `setQuality('high' \| 'medium' \| 'low' \| 'auto')`, `getQuality()` | what the map draws less of on a weaker device: its pixels, the sun's shadows, the 3D Tiles far away; `'auto'` steps down while the frames stay slow, the `'quality'` event ([performance](./guide/performance#quality)) |
| `setTargetFrameRate(rate?)` | the frames a second the map draws at most, none for the display's rate ([performance](./guide/performance#frame-rate)) |
| `setSun({ date } \| { azimuth, altitude }, opacity, night)` | the sun's shadows of buildings, trees, models and relief, the night after it sets: lit windows and streets ([sun and shadows](./guide/basemaps#sun-and-shadows)); `sunPosition(date, lonLat)` |
| `setTime(time)`, `getTime()`, `play({ speed, range, loop })`, `pause()`, `isPlaying()`, `setClock`, `getClock` | the map's clock: the time the layers that follow it show (rasters by `{time}`, features and 3D Tiles by their dates, winds and the sun with `clock`), a `'time'` event ([Time](./guide/time)) |

### Flows and the models' files

| Function | |
|---|---|
| `map.readGrids(url \| bytes)` | `Promise<Grid[]>`: a GRIB2 or classic NetCDF file's grids (name, units, level, time, bounds, values), read in a worker by the grid module |
| `windFields(grids, { u, v, level })` | the wind's east and north components paired by time, a flow layer's `fields` |
| `windAt(fields, time, lonLat)` | the wind `[u, v]` (m/s) at a place and time, between two hours their mix |
| `flowFieldFromImage(url, { bounds, u, v })`, `flowFieldsFromImage(url, { …, count })` | a field (or several, one under the other) from an image, the components in red and green |
| `vectorTiles().streetWind({ wind, size, cell, height, minZoom })` | a flow layer at street level round the style's buildings, its flow computed in a worker; `setWind([u, v])` turns it at once, `computed` resolves with the first square |

## Events and picking

| | |
|---|---|
| `on(type, listener)` | returns the function that stops listening; see [Events](./guide/events) |
| `pickFeature(point, { radius, layers })` | `{ layer, index, feature }`; waits for the GPU (a stall): for clicks |
| `pick(point, radius, layers)` | `{ layer: id, index }`, the same way |
| `pickSurface(point)`, `surfaceAt(lonLat)` | what is drawn under a point, or the top of what stands at a position (a roof, a mesh), and its height above the relief ([surfaces](./guide/events#surfaces)) |
| `hoverPicking = { radius, layers }` | what the `hoverfeature` event looks for under the pointer, picked without waiting for the GPU |
| `report({ seconds })` | where the map spends its time, recorded for `seconds` (default 5): its frames, the GPU by layer, the long tasks, the requests by server, the layers, and the causes of slowness with what to do ([a report](./guide/performance#a-report-of-a-running-map)) |
| `setGpuTiming(on)`, `gpuTimings()` | the GPU time of each part of the last frames (WebGPU's `timestamp-query`) |
| `stats()` | tile counters of the raster layers |
| `memory()` | `{ budget, held, layers }`: the GPU memory the layers' tiles hold (bytes), each layer's, within `memory` ([GPU memory](./guide/devices#gpu-memory)) |

## Overlays

| | |
|---|---|
| `new Marker({ element, anchor, offset, draggable, height, className })` | `setLonLat`, `setHeight(height, base)`, `addTo`, `remove`, `setPopup`, `on('drag')`; a raised marker has a stem down to what it stands on |
| `new Panel({ element, width, heading, pitch, height })` | an element standing in 3D at a position (a video, a page), metres wide: `setLonLat`, `setPlacement`, `addTo`, `remove` ([3D panels](./guide/overlays#panels)) |
| `new Popup({ closeButton, closeOnClick, maxWidth, anchor, offset })` | `setLonLat`, `setHTML`, `setText`, `setDOMContent`, `addTo` |
| `addControl(control, position)`, `removeControl(control)` | `NavigationControl`, `ScaleControl`, `TimeControl` ([Time](./guide/time)), `SearchControl`, `MinimapControl`, `AttributionControl`, or yours |
| `getContainer()`, `getCanvas()`, `destroy()` | |

## Data and helpers

| | |
|---|---|
| `geoplateformeWmts(layer, options)`, `geoplateformeWms(layers, options)` | raster options of the Géoplateforme's layers, crediting the IGN; `matrixSet: '2154_10cm_6_20'` (WMTS) or `crs: 'EPSG:2154'` (WMS) for Lambert-93 |
| `bdtopoBuildings(box, { defaultHeight, color })`, `bdtopoRoofs(defaultHeight)`, `batiments3d(options)` | the options of the BD TOPO buildings of a box (`addExtrusions`: up to their ridge under a roof of its height where the BD TOPO gives it), their height and roofs alone, and of the IGN's Bâtiments 3D (`addTiles3d`, `geoid` set) |
| `LIDAR_HD_FOOTPRINTS` | the footprints of LiDAR HD as cartes.gouv.fr shows them, MapLibre styles for `vectorTiles`: its survey blocks (`blocks`) and its tiles (`tiles`) ([a survey cut in tiles](./layers/pointclouds#a-survey-cut-in-tiles)) |
| `vpcFiles(vpc)` | the files of a Virtual Point Cloud over the view, from its URL or itself: `files` of `addPointCloud` (`url: '….vpc'` reads it so) ([a virtual point cloud](./layers/pointclouds#a-virtual-point-cloud)) |
| `lidarHd(options)`, `lidarHdFiles` | the IGN's LiDAR HD over France as one point cloud (`addPointCloud`): its tiles around the center opened as the camera moves, from zoom 14; the files of its tiles over a box (the vector tiles of their footprints, as cartes.gouv.fr shows them) ([a survey cut in tiles](./layers/pointclouds#a-survey-cut-in-tiles)) |
| `geoplateformeWfs(typeName, [west, south, east, north], { count, signal, srsName })` | the Géoplateforme's features in a box, as GeoJSON (in `srsName` if given, reprojected by the layers) |
| `ogcFeatures(url, collection, { bbox, filter, crs, properties, count })` | the features of an OGC API - Features collection as GeoJSON: by box, by a CQL2 filter, in another CRS, paged by their links ([OGC APIs](./guide/ogcapi)) |
| `ogcTiles(url, { tileMatrixSet })`, `ogcMapTiles(url, options)`, `ogcSource(url, { tileMatrixSet })` | an OGC API - Tiles tileset read from its metadata: its template and levels, a raster layer's options (in another tile matrix set than Web Mercator, its `grid`, reprojected by the map), a style's source (vector or raster, as the tileset is; a vector tileset in another tile matrix set redrawn as Web Mercator tiles by the workers) ([OGC APIs](./guide/ogcapi)) |
| `wmtsGrid(capabilitiesUrl, layer, matrixSet)`, `parseWmtsGrid(xml, layer, matrixSet)` | the `TileGrid` of a WMTS layer, for `addRaster({ url, grid })` |
| `parseTileMatrixSet(json, limits)` | the `TileGrid` of an OGC 2D Tile Matrix Set (JSON), a tileset's limits in it, for `addRaster({ url, grid })` ([projections](./guide/projections#from-ogc-api-tiles)) |
| `getCrs(crs)`, `registerCrs(name, crs)`, `lambertConformalConic(…)`, `transverseMercator(…)` | CRSs: built in (EPSG:4326, 3857, 2154, 3942-3950, UTM), proj4's converters, or yours ([projections](./guide/projections)) |
| `reproject(data, crs)` | GeoJSON in a CRS (default the one its `crs` member names) to longitudes and latitudes |
| `parseKml(text)`, `parseGpx(text)`, `parseTopoJson(topology, name)`, `loadShapefile(source)`, `parseCsv(text)` | other formats as GeoJSON ([formats](./layers/features#other-crss-and-formats)) |
| `parseKlv(bytes)`, `klvCamera(frame)`, `klvCameraAt(frames, time)` | a video's KLV metadata (MISB ST 0601, from its MPEG-TS file or packets alone), the camera of a frame ([a drone's video](./guide/video#a-drone-s-video)) |
| `loadCollada(url)`, `parseCollada(text, images)` | a COLLADA model (BIM and CAD exports) as a glTF binary for `addModels({ data })` ([COLLADA](./layers/models#collada-and-bim-models)) |
| `loadIfc(url \| bytes, { webIfc })` | an IFC model (BIM) read by web-ifc in a worker: `storeys` (each meshed by `load()` into a glTF binary), `elements`, `properties(element)`, `place` (its map conversion, else its site) ([IFC](./layers/models#ifc-models)) |
| `IGN_ATTRIBUTION`, `OPENFREEMAP_ATTRIBUTION`, `TERRAIN_TILES_ATTRIBUTION` | credits of the sources, for `customAttribution` or `attribution` |
| `setRequestHeaders(prefix, headers)` | headers added to every request isard makes to URLs starting with `prefix`, from the page, its workers and its engine: an access token for private sources ([private sources](./guide/geoplateforme#private-sources)) |
| `setAllowedOrigins(origins, { onRefused })` | on a closed network: isard's requests (the page's, its workers', its engine's) go only to these origins and the page's, any other refused before it goes out and reported (`onRefused`, by default a warning once per origin); without origins, any again ([on a closed network](./guide/closed-network): `npx isard-assets` gathers the files isard takes from third-party hosts) |
| `GLYPHS_URL`, `DEFAULT_FONT` | the default glyphs (OpenFreeMap's fonts) and font of labels |
| `new PMTiles(url \| blob)`, `zxyToTileId`, `tileIdToZxy` | a PMTiles archive's `header()`, `metadata()`, `tile(z, x, y)` |
| `basicStyle(source, layers)` | a plain MapLibre style for vector tiles known by their layers' names |
| `parseColor(color)`, `interpolate(stops, zoom)` | a CSS color as RGBA 0-1; the value of zoom stops at a zoom |
