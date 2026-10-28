# React Native

`isard-react-native` puts the map in a React Native app: `<IsardMapView>` holds isard's page in a WebView, the app's
props and ref driving it. The map runs as it does in a browser (WebGL2, WebAssembly, its workers), on iOS 15 and later
and on recent Android; the app speaks to it in messages.

<PhoneExample slug="react-native/places" />

Above, the app runs on the web through [React Native for Web](https://necolas.github.io/react-native-web/): the same
component holds the same page in an iframe, with the same messages as in the app's WebView, so what runs here runs in
the app. Tap a place, or fly to one.

::: code-group

<<< @/../examples/react-native/places/main.tsx [React Native]

:::

## Installation

```sh
npm install isard-react-native react-native-webview
```

`react-native-webview` is the app's own (`npx expo install react-native-webview` in an Expo app). On the web, a
bundler that resolves the `browser` field (or `.web.tsx` files, as Metro and Expo do) takes the iframe instead.

## The view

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
| `onReady` | the map is there, its first layers added |
| `onClick` | a tap: the screen point, the position, and the feature there of the app's layers (`{ layer, properties }`) |
| `onMoveEnd` | the camera stopped: `{ center, zoom, pitch, bearing }` |
| `onError` | the page failed (the map could not be made, a layer refused) |
| `isardUrl` | where the page loads isard from (`dist/index.js`, its engines and workers next to it): the npm package on jsDelivr by default, or a copy of yours (offline, a locked-down network) |

The ref: `setCamera`, `easeTo(camera, duration)`, `flyTo(camera, duration)`, `getCamera()`, `pickSurface(point)` (what
is drawn under a point: a roof, a mesh, the ground), each a promise the page answers.

## The phone's location

The device's position comes from the app, not the page: [`expo-location`](https://docs.expo.dev/versions/latest/sdk/location/)
watches it (`npx expo install expo-location`, its permission's text in `app.json`), and the app draws it as layers of
the view, a dot within the circle of its accuracy, their data set again as it moves (`setData` in the page). A button
follows it, the view's ref easing the camera to each new position; a move of the user's own stops the following.

<PhoneExample slug="react-native/location" />

Above, the browser's geolocation answers in place of the phone's (the examples' build puts a few lines over
`navigator.geolocation` in place of `expo-location`, as Expo's web module does); refused, or without one, the IGN's
head office stands in for the position.

::: code-group

<<< @/../examples/react-native/location/main.tsx [React Native]

:::

## What crosses the bridge

The app and the page exchange JSON: the layers are plain data (a color, a width, a ramp of stops), not functions of a
feature's properties as the TypeScript API takes them; a layer is sent again only when it changed, and a change of its
data alone is `setData` in the page. Heavy data sent at every frame (millions of values a second) is better computed
in the page than sent over the bridge.

The map uses the phone's GPU and memory as a page does: a heavy scene (3D Tiles, the whole 3D vector map) may be
closed by iOS on an older phone, in which case the view loads the page again and makes the map again from its props.
