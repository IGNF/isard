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
once it is drawn. A layer that cannot be added (its file not found, an option refused) is left out, and the map's
[`error` event](./events#errors) tells it.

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

They are made by [`isard/ui`](./overlays), loaded only for a map that lists some. A control of your own is added with `map.addControl(control, position)`.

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

## Save and open again

`map.toSpec()` gives the map's description back: the scene's settings and the controls as they were given, the camera
as it stands, the layers added from a description (`create`'s `layers`, `map.add`, `map.load`) still on the map. JSON
when what was given is: saved, sent, and given to `GeoMap.create` again, it makes the same map, its dates (`time`, `sun`, a raster's `times`)
read back from their text. The layers added by their own method (`addLines`…) are not in it.

```ts
localStorage.setItem('map', JSON.stringify(map.toSpec()));
// …
const map = await GeoMap.create(element, JSON.parse(localStorage.getItem('map') ?? '{}'));
```

`map.setSpec(description)` brings a map to another description, only what changed applied, as MapLibre's `setStyle`:

- the scene's settings by their setters (`setBasemap`, `setTerrain`, `setSky`…); a setting no longer given goes back
  to its default, the description being the whole map; a map keeps its body (another one throws);
- the camera moved where `center`, `zoom`, `pitch` or `bearing` changed;
- the controls replaced where their description changed;
- each layer found again by its `id`, else by its place among those of its type: kept when its description is the
  same, restyled when only its style changed, given its new data when they changed (a new URL downloaded), made anew
  when its type or what it takes at creation changed; the layers no longer described removed, the new ones added, all
  in the description's order.

The files are read before the layers change: one that cannot be read rejects, the layers left as they were. A
control of an unknown type rejects as well: the controls stay as they were, the layers change all the same. A
description given while another is still being applied comes after it, and the map ends as the last one says.

```ts
const spec = map.toSpec();

await map.setSpec({
  ...spec,
  basemap: 'ign-ortho',
  layers: spec.layers?.map((layer) => (layer.id === 'routes' ? { ...layer, color: '#2980b9' } : layer)),
});
```

Give the layers an `id` when a description changes: a layer known by its place is made anew when one is inserted
before it.
