# The map

`<IsardMap>` takes the [options of `GeoMap.create`](../reference/) as props, and fills its element: give it a size
(`style`, `className`). Its children are drawn once the engine is loaded, asynchronously; under React's StrictMode, the
map of the first mount is dropped as it should be.

| Props | |
|---|---|
| `center`, `zoom`, `pitch`, `bearing` | the camera at creation, then left to the user's gestures |
| `camera` | a camera the map follows: set again whenever it changes |
| `basemap`, `hillshade`, `terrain`, `projection`, `minZoom`, `maxZoom`, `maxPitch`, `sky`, `sun`, `time`, `atmosphere`, `background`, `loading`, `quality`, `targetFrameRate`, `collisions`, `orthographic`, `gestures` | taken again when they change |
| `preset`, `body`, `interactive`, `ariaLabel`, `memory`, `antialias`, `workers`, `glyphs`, `attributionControl`, `layers`, `controls`, the URLs of the engine | read at creation: a new `key` makes the map anew (`key={bodyName}` to change of body) |
| `onClick`, `onMove`, `onMoveStart`, `onMoveEnd`, `onHover`, `onHoverFeature`, `onIdle`, `onResize`, `onRender`, `onLeave`, `onQuality`, `onGpuLost`, `onClipVolume`, `onTime`, `onMapError` | the map's [events](../guide/events) |
| `hoverPicking` | what `onHoverFeature` picks: `{ layers, radius }` |
| `onLoad(map)`, `onError(error)` | the map created, or its creation failed (no WebGPU, the engine not found) |

The ref is the `GeoMap` once created, for what has no component (`flyTo`, `pickFeature`, `setFirstPerson`…):

```tsx
const map = useRef<GeoMap>(undefined);
<IsardMap ref={map} …/>
<button onClick={() => map.current?.flyTo({ center: paris, zoom: 16 })}>Paris</button>
```

A controlled camera keeps it in a state:

```tsx
const [camera, setCamera] = useState<Partial<Camera>>({ center: [2.35, 48.85], zoom: 14 });
<IsardMap camera={camera} onMove={setCamera} />
```

Under the map, the [hooks](./hooks) give it to any component.
