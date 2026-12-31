# Coming from MapLibre

What a MapLibre page writes, and what it becomes. isard reads MapLibre's styles, expressions and filters; its layers are
objects, not names in a style.

| MapLibre | isard |
|---|---|
| `new maplibregl.Map({ container: 'map', … })`, then `map.on('load', …)` | `const map = await GeoMap.create('map', { … })`: the map is ready |
| `style: 'https://…/style.json'` | `map.vectorTiles({ style })`, then `.vectors()` and `.labels()`; or a named `basemap` |
| `addSource`, then `addLayer({ type: 'fill', source, paint: { 'fill-color': 'red' } })` | `const fills = map.addFills({ data, color: 'red' })` |
| `data: 'https://…/a.geojson'` | `await map.load({ type: 'fills', data: 'https://…/a.geojson' })` |
| `setPaintProperty('id', 'fill-color', 'blue')` | `fills.setStyle({ color: 'blue' })` |
| `getSource('id').setData(data)` | `fills.setData(data)` |
| `addLayer(layer, 'before-id')` | `before: layer`, the layer itself; one that is not on the map is an error, as in MapLibre |
| `map.on('click', 'id', fn)` | `map.on('click', async ({ point }) => { const hit = await map.pickFeature(point, { layers: [fills] }); })` |
| `mousemove`, `mouseout`, `zoomend`, `rotateend`, `pitchend` | `hover`, `leave`, `moveend` |
| `flyTo({ center, zoom, duration })` | `flyTo({ center, zoom }, { duration })` |
| `center: { lng, lat }` | `center: [lng, lat]` |
| `map.remove()` | `map.destroy()` |

The camera's two lines are read as MapLibre writes them too, in TypeScript as in JavaScript; `getCamera` gives a pair.
An event the map does not have, a `before` that is not on the map, data that is no GeoJSON and a color that is not one
are errors at the call. A layer's option it does not know (`'fill-color'`) is left out without a word: TypeScript tells
it.
