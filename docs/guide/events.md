# Events and picking

## Events

```ts
const off = map.on('hover', ({ point, lonLat }) => { /* … */ });
off(); // stops listening
```

| Event | When | Payload |
|---|---|---|
| `movestart`, `move`, `moveend` | the camera starts moving, moves, stops (no gesture held, no animation) | the camera |
| `hover` | the pointer moved over the map, at most once per frame, inside the frame | `{ point, lonLat }` |
| `hoverfeature` | what is under the pointer, a frame or two after `hover`, picked without stalling the GPU | `{ point, lonLat, hit }` |
| `click` | a press and release without drag | `{ point, lonLat }` |
| `leave` | the pointer left the map | |
| `resize` | the container changed size | `{ width, height }` |
| `render` | a frame was drawn | `{ ms }`: the engine's time |
| `idle` | everything in view is loaded and drawn | |
| `time` | the map's time changed, or its clock started or stopped ([Time](./time)) | `{ time, playing }` |
| `quality` | `setQuality`, or `quality: 'auto'` a level down or up ([performance](./performance#quality)) | `{ quality }` |
| `clipvolume` | the clipping volume moved or was sized by its handles (`setClipVolume` does not send it) | |
| `error` | something could not be loaded: a layer's tiles or file, the relief, a layer of `create`'s `layers`; in React, a style or an option refused ([Errors](#errors)) | `{ error, message, layer, id, source, url }` |
| `gpulost` | the WebGPU device was lost (a phone taking its memory back) and the map made again, lighter, once the new device is there; `restored` false when the browser gives none, the map then blank ([devices](./devices#a-gpu-device-lost)) | `{ reason, message, losses, restored }` |

`point` is in CSS pixels from the top left of the map; `lonLat` is the ground under it, on the relief itself, and
undefined above the horizon.

What a listener changes is drawn: in the same frame for `hover`, in one more frame for the others, `idle` told after it.
Setting a layer's number, text or boolean to the value it has asks for no frame. New data, a camera or
`map.requestRender()` always does: a `render` listener that sets one at each frame keeps the map drawing without end, as
with MapLibre. A listener added while its event is told waits for the next one.

## Errors

```ts
map.on('error', ({ message, layer, url }) => { /* … */ });
```

In React, a layer's style or an option of the map that is refused is told there too (`onMapError`), rather than thrown.

As in MapLibre, a failure goes to the listeners of `error`, or to the console when there are none. A server that is down
is told once for each layer, not at each tile nor each retry. The next failure of the layer is told once something of it
has loaded since, a minute later at the earliest. A tile that does not exist (404) is not an error.

`layer` is the layer concerned; `source` is `'terrain'` for the relief; `id` names a layer of `create`'s `layers` that
could not be added (its `id`, else its place: `'layers[2]'`): the map is there without it. What failed during `create`
is told to the first listener set after it. `url` is the URL as it was given. In `message`, `url` and `error`, passwords
and the values of query parameters are replaced by `…`, but those of the OGC services and of the tiles; a key written in
the path of a URL is not recognized.

## Keyboard

The map is reached with Tab (the canvas is focusable, outlined when focused from the keyboard, named by `ariaLabel`,
'Map' by default); once it has the focus, as in MapLibre:

| Key | |
|---|---|
| arrows | pan by 100 pixels |
| Shift + left, right | rotate by 15° |
| Shift + up, down | tilt by 10° |
| `+` or `=`, `-` | zoom in, out (with Shift: two levels) |
| `0` | face north, level the view |

Keys held with Ctrl, Meta or Alt, and keys typed in a field over the map (a popup's input), are left alone. The moves
are short animations, instant under `prefers-reduced-motion`. `gestures: { keyboard: false }` turns the keys off
(`interactive: false` too, and the canvas is then not focusable). The navigation control's buttons are plain buttons,
with labels.

At street level (`map.setFirstPerson`), the arrows turn the eye and the keys fly it, as a game's: W, A, S, D forward,
left, back and right (Z, Q, S, D on an AZERTY keyboard: the keys are told by their place), E and Q (A on AZERTY) up
and down, Shift four times as fast; 10 m/s at 10 m above the ground, as fast as its height higher (`flySpeed`).

## Gestures

Each gesture is turned on or off and its speed set, at creation (`gestures`) or later (`map.setGestures`, the ones
given changed, the others kept), as iTowns' and MapLibre's controls are:

```ts
const map = await GeoMap.create(element, { center, zoom, gestures: { scrollZoom: false, rotateSpeed: 0.5 } });

map.setGestures({ doubleClickZoom: false }); // while a drawing takes double clicks
map.getGestures(); // every one, with its value
```

| | Default | |
|---|---|---|
| `dragPan` | true | a drag moves the map |
| `dragRotate` | true | a drag with the right button, Ctrl or Shift turns and tilts it |
| `rotateAroundPointer` | true | that turn goes around what is under the pointer (a roof, a mesh, the relief), else the screen center |
| `scrollZoom` | true | the wheel and the touchpad zoom; off, the page scrolls over the map |
| `doubleClickZoom` | true | a double click zooms in (Shift: out) |
| `touch` | true | two fingers pinch, turn and tilt |
| `keyboard` | true | the keys above, the flight at street level |
| `inertia` | true | a pan keeps going on release, slowing down |
| `zoomSpeed`, `rotateSpeed`, `flySpeed` | 1 | how fast the wheel zooms, a drag turns and tilts, the eye flies |

`interactive: false` turns them all off.

## Projecting

```ts
map.project([2.35, 48.85]);   // [x, y] CSS pixels, undefined behind the camera or past the globe's horizon
map.unproject([400, 300]);    // [lon, lat] on the relief, undefined above the horizon
```

## Surfaces

```ts
map.pickSurface([400, 300]); // { lonLat, height }: what is drawn under the point, on a roof as on the ground
map.surfaceAt([2.35, 48.85]); // metres above the relief of the top of what stands there (a roof, a mesh), 0 on it
map.altitudeAboveSea([2.35, 48.85]); // the relief's altitude there above the sea, metres
map.elevationAt([2.35, 48.85]); // its height as it is drawn: above the ellipsoid where the geoid raises it
map.metersPerPixel(); // metres per CSS pixel at the center (a scale bar), or at a point
```

`pickSurface` reads the copy of the scene's depth the map keeps (taken once the camera stops, a pixel every 4 CSS
pixels): the position the pointer meets, on a building or a 3D Tiles mesh as well as on the relief, at once. `surfaceAt`
draws the scene from straight above a position: the top of what stands there, whatever the camera sees in front of it
(a marker dragged over roofs); its answer is read back a frame or two later, undefined until then (ask again on the
next `render` event), and measured again every 250 ms at most. Neither waits for the GPU; `elevationAt` reads the copy
of the relief's tiles the map keeps.

## Picking features

```ts
const hit = await map.pickFeature(point, { radius: 8, layers: [stations] });
if (hit) console.log(hit.layer, hit.index, hit.feature?.properties);
```

The pickable layers (networks, lines, circles, extrusions, models, 3D Tiles, point clouds, volumes, vector tiles, shader
and custom layers) are drawn once more into an offscreen target, each feature
colored by its number, clipped to the pixels around the point, which are read back: the cost does not depend on the
number of features, and picking on every `hover` is fine. Within `radius`, the feature nearest to the point wins;
`layers` restricts the search (the others hide nothing). Fills are tested on the CPU against the ground position.

`map.pick(point, { radius, layers })` is the raw form: `{ layer, node, index }`, the layer's id, for a layer of vector
tiles the tile holding the feature (`node`), and the feature's index (in that tile, else in the layer).

`pickFeature` and `pick` resolve once the GPU is done, a frame or two later: the main thread does not wait for it.
For hover effects, `hoverfeature` asks the GPU during the frame the pointer moves in and reads its answer on a later
one:

```ts
map.hoverPicking = { radius: 8, layers: [stations] };
map.on('hoverfeature', ({ hit }) => highlight(hit?.index));
```

It is only computed while it has listeners; `hit` has the shape `pickFeature` returns.
