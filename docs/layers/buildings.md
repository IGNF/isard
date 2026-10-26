# Buildings

```ts
const buildings = map.addExtrusions({
  data,                          // polygons
  height: (p) => p.hauteur ?? 6, // metres over the ground
  base: 0,
  color: '#d9d6cc',
  ramp: [[0, '#fde0c5'], [25, '#d0587e'], [45, '#6c2167']],
  opacity: [[13, 0], [13.6, 0.92]],
});
buildings.setValues(waterDepths); // per building, through the ramp
```

Blocks with depth, lit by the side they face, darker towards their foot. In relief, the walls stand on the ground and
the roof at its height over the ground at the centroid. A translucent layer draws its depth first: each pixel shows
its nearest face only.

## Facades

`facades: true` draws the windows on the walls: a grid of bays (3 m) and floors (3.2 m) along each wall and up from
its foot, glass by day (some panes lighter, some darker), the same windows lit at night (one in three, not on the
ground floor). Far away, where the windows would shimmer, the walls take their even tone. `vectors({ facades: true })`
does the same for the buildings of a basemap.

## Roofs

Flat by default. `roof` gives each building a shape, one of OpenStreetMap's `roof:shape` (`hipped`, `gabled`,
`pyramidal`, `mansard`; the others drawn as the nearest of them), or `generated` from its outline (hipped, or gabled if
it is long, under 450 m²; a mansard under 3000 m²; flat past that); `roofHeight` its height in metres (by default, as
its slopes make it):

```ts
map.addExtrusions({ data, height: (p) => p.hauteur ?? 6, roof: (p) => p.roof_shape ?? 'generated' });
```

A roof is the lower envelope of planes rising from the outline's edges, fitted into the building's height (at most
half of it). A concave outline (an L, a T) is roofed in wings, their eaves level; one with a courtyard, or too ragged,
stays flat. The roofs are geometry: changing `roof` or `roofHeight` with `setStyle` builds the blocks again.

The BD TOPO gives each building the altitudes of its eaves and, in most towns, of its ridge: `bdtopoRoofs()` raises
each one to its ridge under a roof as high as from its eaves to its ridge (flat under half a metre), and keeps its
`hauteur` (its eaves) under a generated roof where the ridge is unknown:

```ts
map.addExtrusions({ data: await geoplateformeWfs('BDTOPO_V3:batiment', box), ...bdtopoRoofs() });
```

## Tiles

For a tiled source (BD TOPO vector tiles), the application loads the tiles and hands their buildings over; GeoJSON,
or typed arrays decoded in a worker:

```ts
buildings.setTile('15/16604/11274', { arrays: { points, ringStart, polygonStart, feature }, properties });
buildings.removeTile('15/16604/11274');
```

## Colored by a network

Each building is joined once to the two ends of its nearest street and the cost from each; the engine then reads the
network's node values on the graphics card. The buildings recolor with the network in the same frame, at no cost.

```ts
buildings.linkNetwork(network, maxSeconds);
buildings.setAnchors(Float32Array.from(anchors.flatMap((a) => [a.nodeA, a.nodeB, a.costA, a.costB])), tileKey);
```

<LiveExample slug="buildings" height="440px" />
