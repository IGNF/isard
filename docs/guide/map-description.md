# A map in one object

A map can be described in one object: the scene (the basemap, the relief, the sky, the camera), its layers and its
controls, given to `GeoMap.create`. The same description is written by hand, kept in an application's configuration or
sent by a server, and every way of using isard reads it.

```ts
import { GeoMap } from 'isard';

const map = await GeoMap.create(document.getElementById('map')!, {
  center: [2.35, 48.85],
  zoom: 12,
  pitch: 45,
  basemap: 'ign-plan',
  terrain: 'ign',
  layers: [
    { type: 'raster', url: 'https://…/{z}/{x}/{y}.png', opacity: 0.6 },
    { type: 'lines', data: routes, color: '#c0392b', width: 3 }, // a GeoJSON FeatureCollection
  ],
  controls: [
    { type: 'navigation', position: 'top-right', visualizePitch: true },
    { type: 'scale', position: 'bottom-left' },
    { type: 'search' },
  ],
});
```

## Layers

Each layer is its `type` and the options of the `add…` method of that type, as `map.add` takes it: `'raster'` for
`addRaster`, `'lines'` for `addLines`, `'tiles3d'` for `addTiles3d`… ([the types](../api#layers)). They are added once
the map is made, in their order: the first under the others. `create` resolves with them added; each layer's `ready`,
once it is drawn.

## Controls

Each control is its `type`, the corner it goes in (`position`: `'top-left'`, `'top-right'`, the default, `'bottom-left'`,
`'bottom-right'`) and the options of its class:

| `type` | Class | |
|---|---|---|
| `'navigation'` | `NavigationControl` | zoom buttons and compass |
| `'scale'` | `ScaleControl` | the scale bar |
| `'search'` | `SearchControl` | places and addresses, and coordinates typed in |
| `'coordinates'` | `CoordinatesControl` | the pointer's position |
| `'minimap'` | `MinimapControl` | an overview |
| `'time'` | `TimeControl` | the map's time ([Time](./time)) |
| `'attribution'` | `AttributionControl` | the credits, bottom right by default; listed, it takes the place of `attributionControl`'s |

A control of your own is added with `map.addControl(control, position)`.

## Next

The map's description is being made JSON throughout ([#478](https://github.com/IGNF/isard/issues/478)): the feature
layers' styles as MapLibre expressions as well as functions, their data by URL, the layers loaded asynchronously
(PMTiles, GeoPackage…) in it, a JSON Schema; then `map.toSpec()` and `map.setSpec()`, to save a map and open it again.
