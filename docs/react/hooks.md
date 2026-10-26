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

Under a `<VectorTiles>`, `useVectorTiles()` gives its tiles (undefined until the map is there), for a part of your own
drawn from them; remove its layer on the way out, the tiles staying:

```tsx
function StreetWind() {
  const tiles = useVectorTiles();
  useEffect(() => {
    const flow = tiles?.streetWind();
    return () => flow?.remove();
  }, [tiles]);
  return null;
}
```
