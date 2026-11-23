# The view

```tsx
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';

const map = useRef<IsardMapViewHandle>(null);

<IsardMapView
  ref={map}
  style={{ flex: 1 }}
  options={{ center: [2.35, 48.85], zoom: 13, pitch: 50 }}
  layers={[{ id: 'stops', type: 'circles', data: stops, color: '#e8590c', radius: 8 }]}
  onClick={({ lonLat, feature }) => setPicked(feature)}
  onMoveEnd={(camera) => setZoom(camera.zoom)}
/>;

await map.current?.flyTo({ center: [2.2945, 48.8584], zoom: 16 });
```

| Prop | |
|---|---|
| `options` | the map's options at its creation, as `GeoMap.create` takes them: `center`, `zoom`, `pitch`, `bearing`, `basemap`, `terrain`, `preset`, `maxPitch`… (read when the page loads) |
| `layers` | the map's layers, the last on top: the options of `map.add` (a layer's `type` and its `add…` options) with an `id`; changed, a layer's data is set again, another option builds it again |
| `onReady` | the map is there, its first layers added: `(view) => …`, the view's handle (what the ref gives) for the calls made once, in place of an effect; again if the page loads again |
| `onClick` | a tap: the screen point, the position, and the feature there of the app's layers (`{ layer, properties }`) |
| `onMoveEnd` | the camera stopped: `{ center, zoom, pitch, bearing }` |
| `onError` | the page failed (the map could not be made, a layer refused) |
| `isardUrl` | where the page loads isard from (`dist/index.js`, its engines and workers next to it): the npm package on jsDelivr by default, or a copy of yours (offline, a locked-down network) |

The ref: `setCamera`, `easeTo(camera, duration)`, `flyTo(camera, duration)`, `getCamera()`, `pickSurface(point)` (what
is drawn under a point: a roof, a mesh, the ground), each a promise the page answers; and the rest of isard's API
(`api`, `make`, `module`, `valueOf`, `get`, `set`: see [the whole API](./api)).
