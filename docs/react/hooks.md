# Hooks

Under the map, `useMap()` gives the `GeoMap`, and `useMapEvent(type, listener)` listens to one of its events while the
component is mounted (the listener may change at each render):

```tsx
function Coordinates() {
  const [lonLat, setLonLat] = useState<LonLat>();
  useMapEvent('hover', (e) => setLonLat(e.lonLat));
  return <output>{lonLat?.map((v) => v.toFixed(5)).join(', ')}</output>;
}
```

`useMapRedraw(draw)` calls `draw` after each frame of the map and at once whenever it changes (an overlay of your own,
`draw` from a `useCallback` of what it shows); `useMapRedraw(resample, 'idle')` once what is in view has loaded.
`useFrame(callback)` runs at each of the browser's frames while mounted. What a component loads (data, models, IFC
files, panoramas) has its hooks and components too: [loading data](./loading).

Under a `<VectorTiles>`, `useVectorTiles()` gives its tiles (undefined until the map is there), for a part of your own
drawn from them that has no component (`<Trees>`, `<Labels>`, `<StreetWind>`… have theirs).
