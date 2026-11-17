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

## As JSON

The whole description can be JSON: written in a file, sent by a server, kept in a database.

- **Styles and filters as expressions**: the feature layers take MapLibre expressions of their features' properties
  where TypeScript takes functions (`color: ["get", "color"]`, `filter: ["==", ["get", "kind"], "river"]`):
  [styles as expressions](../layers/features#styles-as-expressions).
- **Data by URL**: a feature layer's `data` may be a GeoJSON file's URL, downloaded before the layer is added.
- **Layers read from a file or a server**: `{ type: 'pmtiles', url }`, `'mbtiles'`, `'geopackage'`, `'nitf'`,
  `'photo'`, waited for. `GeoMap.create` adds a description's layers in their order, their files downloaded all at
  once first; `map.load(spec)` adds one.

```json
{
  "center": [2.35, 48.85],
  "zoom": 12,
  "basemap": "ign-plan",
  "layers": [
    { "type": "pmtiles", "url": "https://…/world.pmtiles" },
    {
      "type": "lines",
      "data": "https://…/routes.geojson",
      "color": ["match", ["get", "kind"], "motorway", "#c0392b", "#7f8c8d"],
      "width": [[10, 1], [16, 6]]
    }
  ],
  "controls": [{ "type": "navigation" }, { "type": "scale", "position": "bottom-left" }]
}
```

```ts
const description = await (await fetch('/map.json')).json();
const map = await GeoMap.create(element, description);
```

### The schema

The description's JSON Schema comes with the package (`isard/map.schema.json`) and the site
([map.schema.json](/map.schema.json)): an editor completes and checks a description that names it.

```json
{ "$schema": "https://unpkg.com/isard/dist/map.schema.json", "center": [2.35, 48.85], "zoom": 12 }
```

What JSON cannot hold is not in it: the functions (their expressions are), and the options that take one of the map's
objects (`before`: the description's order says it; a mask's or a drape's raster layer).

## Next

`map.toSpec()` and `map.setSpec()`, to save a map and open it again ([#478](https://github.com/IGNF/isard/issues/478)).
