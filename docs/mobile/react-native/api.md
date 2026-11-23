# The whole API

Beyond its layers of data, the view reaches all of isard's API: `view.api` is the map of the page (`GeoMap`), whose
methods run in the page and give a **handle** of what they gave, whose methods are called the same way. The calls are
messages sent in order: they need no `await`. `onReady` gives the view once the map is there (the handle the ref gives
too): the place for what the app adds once, no effect to write.

```tsx
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';

const ready = (view: IsardMapViewHandle) => {
  const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') }); // a VectorTiles of the page
  const city = tiles.vectors({ roofs: 'generated' }); //                             its layer of geometry

  city.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
  tiles.trees();
  tiles.labels();
};

<IsardMapView options={{ center: [2.3376, 48.8606], zoom: 16.2, pitch: 65, basemap: 'none' }} onReady={ready} />;
```

Called again if the page loads again (the WebView's process restarted), it adds them to the map made anew. A handle
kept for later (a layer to change on a tap) goes in a `useRef`, and the view in the handlers through the component's
ref.

What a call gave comes back as plain data through `valueOf`:

```ts
const metres = await view.valueOf(view.api.elevationAt([6.8652, 45.8326]));
```

`make('Marker', …)` makes one of isard's classes, `module('isard/geoplateforme')` calls an entry point's functions,
`get(handle, name)` and `set(handle, name, value)` read and set a property. The handles' methods are isard's names,
checked by the types: a misspelt one does not compile.

## What the arguments can be

| In the app | In the page |
|---|---|
| numbers, strings, arrays, objects | the same |
| a handle | the object it names |
| a function | a callback: `api.on('hoverfeature', (e) => …)` gets the event as plain data |
| a `Date` | a `Date` |
| a `Uint8Array`, an `ArrayBuffer` | the same bytes |
| `ref('isStreet')`, `ref('isard/geoplateforme:batiments3d')` | one of isard's exports |
| `js("(l) => l.type === 'fill-extrusion'")` | a JavaScript expression, `isard` and `map` in its scope |
| `prop('hauteur', 6)` | a function of each feature's properties |

Most examples have their React Native version beside their TypeScript, React and Python, made this way (not those of
IFC models, three.js, WebXR, the custom element and the diagnostics).
