# Volumes

`map.addVolumes` draws volumes between a floor and a ceiling: airspace and safety areas, corridors, the reach of a
weapon or a sensor. Each floor and ceiling is a height above the ground (the relief under it), the sea or the ellipsoid, so a
control zone can rise from the surface to 1500 m above the sea while a corridor stays 150 to 600 m above the valley it
follows. The volumes are translucent, hidden by the relief where it stands before them, and picked like the other
feature layers.

```ts
import { flightLevel, rangeRings } from 'isard';

const volumes = map.addVolumes({
  data: airspace, // GeoJSON
  color: (p) => p.color,
  floor: (p) => p.floor, // metres
  floorReference: (p) => p.floorReference, // 'ground' (default), 'sea' or 'ellipsoid'
  ceiling: (p) => (p.ceilingFl ? flightLevel(p.ceilingFl) : p.ceiling),
  ceilingReference: 'sea', // the default
  radius: 6000, // a point's circle, metres
  width: 3000, // a line's corridor, metres across
  opacity: 0.35, // the default
});
```

## Shapes

| Geometry | Volume |
|---|---|
| `Polygon`, `MultiPolygon` | the polygon, holes included |
| `Point`, `MultiPoint` | a circle of `radius` metres round each point (72 points on the sphere) |
| `LineString`, `MultiLineString` | a corridor of `width` metres across along each line, its ends round |

`circleRing(center, radius)` gives one circle as a ring of positions.

## Floors and ceilings

- **Above the ground** (`'ground'`): the height is added to the relief's altitude under each point of the floor or the
  ceiling, so the volume follows the valleys and the summits. A floor at 0 above the ground stands on the relief (SFC).
- **Above the sea** (`'sea'`): the height is an altitude above the geoid, the same over the whole volume. It is raised
  with the relief when the relief is exaggerated.
- **Above the ellipsoid** (`'ellipsoid'`): the height a GPS receiver measures from WGS 84, some 45 to 50 m more than the
  altitude in mainland France.
- **Flight levels**: `flightLevel(115)` gives 3505.2 m, the pressure altitude of FL 115 in the standard atmosphere,
  to use above the sea. The real altitude of a flight level differs from it with the day's pressure and temperature.

The walls are cut into short edges, and the floors and ceilings along a grid, so that a height above the ground
follows the relief. A wall is shaded darker than a cap. The floor's and ceiling's edges are drawn along the walls in
`outlineColor` (by default the feature's color), `outlineWidth` pixels wide (default 1.5; 0 for none).

## Testing points and tracks

```ts
volumes.at([5.9, 45.13, 2600]); // the features holding a point (longitude, latitude, metres above the sea)
volumes.along(track); // [{ feature, from, to }]: the stretches of a track in each volume, by point index
```

A height above the ground is measured from the relief as the map has loaded it at that point (`elevationAt`), so test
once the map is idle (`await map.whenIdle()`). The filter applies: hidden features hold nothing.

## Range rings

`rangeRings(center, radii)` gives rings round a point and their labels at the north of each (`"10 km"`), to draw with
`addLines` and `addSymbols`. To draw a reach as a volume, use a point with a `radius`.

```ts
const { rings, labels } = rangeRings([5.904, 45.1261], [10_000, 20_000, 30_000]);

map.addLines({ data: rings, color: '#fff', dash: [3, 2] });
map.addSymbols({ data: labels, text: (p) => p.label });
```

See the [example](../examples/airspace).
