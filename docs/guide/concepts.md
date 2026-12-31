# Concepts

## The camera

The camera has MapLibre's conventions, so settings carry over unchanged: a `center` (longitude, latitude), a `zoom`
(512 px tiles: zoom 0 shows the world in 512 pixels), a `pitch` (degrees from the vertical, up to 70 by default, 85
with `maxPitch`) and a `bearing` (degrees clockwise from the north).

```ts
map.getCamera(); // { center, zoom, pitch, bearing }
map.setCamera({ zoom: 16, pitch: 45 });
map.easeTo({ center: [2.35, 48.85] }, 600); // or { duration, easing }
map.flyTo({ center: [5.72, 45.19], zoom: 13 }, { duration: 2600 }); // zooms out on its way, as MapLibre
map.getBounds(); // [west, south, east, north] of the ground in view, past ±180° across the antimeridian
```

Two projections: `'globe'` (a sphere up to zoom 5, blending into Web Mercator up to zoom 7; under a tilted camera, which
sees much farther than its center, up to three levels later, so that the horizon stays curved) and `'mercator'`.

On the plane, the camera can look through parallel rays (`orthographic: true`, or `map.setOrthographic(true)`): what
stands far is as large as what stands near, at the scale the perspective has at the center, so the zoom keeps its
meaning. A plan seen from above, or a section seen from the side, without vanishing lines (iTowns'
`OrthographicCamera`). Tilted, it sees no horizon: the screen covers so much ground. On the globe, the perspective.

```ts
const map = await GeoMap.create(element, { projection: 'mercator', orthographic: true });
map.setOrthographic(false); // back to the perspective
```

Over relief, the camera does not go under it: tilted towards a hill between it and the point it looks at, or zoomed in
close on a slope, it tilts up, that point kept, so that its eye stays `clearance` metres above the ground (2 by default,
never less than its near plane's distance), as Cesium's
[`enableCollisionDetection`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Scene/ScreenSpaceCameraController.js) does. `collisions: { ground: false }` lets it
through (a view from under the relief, a cave).

With `buildings: true`, it does not go into what stands either (3D Tiles, extrusions, models): an eye among the
buildings (under the roofs round it, or just over them) is brought in before whatever stands between it and the point it
looks at, measured along that line after each frame, its pitch and bearing kept, as a game's camera following a
character. An eye high over the city stays where it is. Following a vehicle down a street (`follow`), the
camera stays in the street, before the facades, rather than inside them or over the roofs. The application's camera
keeps its zoom (`getCamera`): once nothing stands in the way, it is drawn as set again.

```ts
const map = await GeoMap.create(element, { terrain: true, collisions: { clearance: 10 } });
map.setCollisions({ ground: false }); // through the relief
map.setCollisions({ buildings: true }); // before the walls too
```

## Frames on demand

Nothing runs while the map is idle. A frame is drawn when the camera moves, a tile arrives, a layer changes. Pointer
events are coalesced to one per display frame, and the `hover` listener runs inside the frame, before it is drawn:
values set there show at once, a frame earlier than with a library drawing in its own animation loop.

`'idle'` fires once everything in view is loaded and drawn: the end of a load, as MapLibre's.

## Layers and their order

Layers are drawn bottom to top in the order they were added; `before` (or `layer.moveBefore(other)`) puts a layer
under another, `layer.moveBefore(undefined)` on top of all.

The labels of a vector basemap stay above the layers added after them, as MapLibre's `beforeId: firstSymbol` does:
your network, buildings and areas go between the basemap's areas and its labels. A layer moved to the top
(`moveBefore(undefined)`) goes over the labels too.

Consecutive raster layers are composited in one pass over the ground: the basemap, a veil, the hillshade cost one
draw call. A layer in between splits the stack, which is how a fill can sit between the basemap and the hillshade.

## Adding and removing

A layer is added by an `add…` method that takes one options object, `before` among them (`Placement`: where it
goes; `addCustomLayer` takes your object, then its placement), and removed by the handle it returns:

| Added by | Returns | Removed by |
|---|---|---|
| `addLines`, `addFills`, `addCircles`, `addVolumes`, `addSymbols`, `addExtrusions`, `addRaster`, `addNetwork`, `addTiles3d`, `addSplats`, `addPointCloud`, `addModels`, `addProjectedImage`, `addVideo`, `addTrees`, `addGround`, `addFlow`, `addStreetWind`, `addShaderLayer`, `addCustomLayer`, `add({ type, … })` | the layer, at once | `layer.remove()` |
| `addPhoto`, `addPmtiles`, `addMbtiles`, `addGeoPackage`, `addNitf` | a `Promise` of the layer (or of the vector tiles of a vector archive) | `layer.remove()`, `tiles.remove()` |
| `addPanoramas` | the panoramas (`ready` once read) | `panoramas.remove()` |
| `vectorTiles()` | the vector tiles, at once; their layers (`vectors()`, `labels()`…) each a layer | `tiles.remove()` (all of them), `layer.remove()` (one) |
| `new Marker()`, `new Popup()`, `new Panel()` (`isard/ui`) then `.addTo(map)` | the overlay itself (chained) | `overlay.remove()` |
| `addControl(control)` | the map (chained) | `removeControl(control)` |

A method returns a `Promise` when the layer cannot exist before a download: the photo's image (its size makes its
frame), the archive's header (raster or vector), the panoramas' positions and cameras. Every
other `add…` returns its layer at once, before anything is loaded: its `ready` resolves once the map has drawn it with what it shows in view
(it rejects when the [GPU is lost](./devices#a-gpu-device-lost) for good).
`map.destroy()` removes everything.

## Coordinates and precision

Positions are given in degrees. Everything is computed in f64 on the CPU; the GPU receives coordinates relative to the
camera, in pixels at the current zoom, so f32 keeps centimetres at any zoom. Fills are split into high and low f32
parts: a veil as large as the world keeps its edges exact.

## The GPU lost

The browser may take the GPU away (a driver reset, a phone taking its memory back, a background tab on mobile). The map
rebuilds its engine and every layer in their order, with the same handles: nothing to do on the application's side.
The device lost, it asks for a new one at once and says so in the console. Custom layers get `onAdd` again, on the
new device.
