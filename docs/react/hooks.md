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
