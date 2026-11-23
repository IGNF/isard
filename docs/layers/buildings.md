# Buildings

::: code-group

```ts [TypeScript]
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

```python [Python]
m.add_extrusions(
    data,                         # polygons
    height=prop("hauteur", 6),    # metres over the ground
    base=0,
    color="#d9d6cc",
    ramp=[[0, "#fde0c5"], [25, "#d0587e"], [45, "#6c2167"]],
    opacity=[[13, 0], [13.6, 0.92]],
    values=water_depths,          # per building, through the ramp
)
```

:::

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

::: code-group

```ts [TypeScript]
map.addExtrusions({ data, height: (p) => p.hauteur ?? 6, roof: (p) => p.roof_shape ?? 'generated' });
```

```python [Python]
m.add_extrusions(data, height=prop("hauteur", 6), roof=prop("roof_shape", "generated"))
```

:::

A roof is the lower envelope of planes rising from the outline's edges, fitted into the building's height (at most
half of it). A concave outline (an L, a T) is roofed in wings, their eaves level; one with a courtyard, or too ragged,
stays flat. The roofs are geometry: changing `roof` or `roofHeight` with `setStyle` builds the blocks again.

The BD TOPO gives each building the altitudes of its eaves and, in most towns, of its ridge: `bdtopoRoofs()` raises
each one to its ridge under a roof as high as from its eaves to its ridge (flat under half a metre), and keeps its
`hauteur` (its eaves) under a generated roof where the ridge is unknown:

::: code-group

```ts [TypeScript]
map.addExtrusions({ data: await geoplateformeWfs('BDTOPO_V3:batiment', box), ...bdtopoRoofs() });
```

```python [Python]
m.add_extrusions(
    geoplateforme_wfs("BDTOPO_V3:batiment", box),
    height=js("isard.bdtopoRoofs().height"),
    roof=js("isard.bdtopoRoofs().roof"),
    roof_height=js("isard.bdtopoRoofs().roofHeight"),
)
```

:::

## Rasters draped on the roofs

`drape` (in `addExtrusions`, or `setDrape`) lays a raster layer on the buildings, as on [3D
Tiles](./tiles3d#rasters-draped-on-them): each point of a face takes the raster's color where it stands, its longitude
and latitude whatever its height. By default on the roofs (`faces: 'all'`: the walls too, the raster stretched down
them); `opacity` times the raster layer's. An ortho on the city, a solar potential or a heat map on the roofs only, with
`ground: false` on the raster (its tiles load as the ground's would, drawn on the buildings alone). The buildings of a
basemap take it too: `vectors({ drape })` (and their 3D buildings, `buildings3d`), `vectorTiles().extrusions({ drape })`;
glTF models as well ([models](./models#rasters-draped-on-them)).

::: code-group

```ts [TypeScript]
const ortho = map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }));
const buildings = map.addExtrusions({ data, height: (p) => p.hauteur ?? 6, drape: { raster: ortho } });
buildings.setDrape({ raster: ortho, faces: 'all' }); // the walls too
map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty }).vectors({ drape: { raster: ortho } }); // a basemap's buildings
```

```python [Python]
isard = m.module("isard")
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg", ground=False))
buildings = m.js.add_extrusions(data=data, height=prop("hauteur", 6), drape={"raster": ortho})
buildings.set_drape({"raster": ortho, "faces": "all"})  # the walls too
```

:::

Each batch of buildings (a tile of a basemap, or the whole set given as `data`) reads the raster's tiles through a page
table of its own over its extent, at the raster's finest level; a building's point is placed in it from the batch's
origin in double precision. Without a drape, it costs nothing.

Examples: [An ortho on the roofs](../examples/ortho-roofs) (3D Tiles), [An ortho on the city's
roofs](../examples/ortho-city) (a vector basemap's buildings), [A BIM building](../examples/bim) (a glTF model).

<LiveExample slug="ortho-city" height="480px" />

## Tiles

For a tiled source (BD TOPO vector tiles), the application loads the tiles and hands their buildings over; GeoJSON,
or typed arrays decoded in a worker:

::: code-group

```ts [TypeScript]
buildings.setTile('15/16604/11274', { arrays: { points, ringStart, polygonStart, feature }, properties });
buildings.removeTile('15/16604/11274');
```

```python [Python]
# The layer as an object of the page, to hand it its tiles
buildings = m.js.add_extrusions(height=prop("hauteur", 6), color="#d9d6cc")
buildings.set_tile("15/16604/11274", tile)  # its buildings: a GeoDataFrame, GeoJSON
buildings.remove_tile("15/16604/11274")
```

:::

`setValues(values, key)` and `setAnchors(anchors, key)` take a tile's key (none: the set given as `data`); `tileKeys`
lists the tiles held, `properties(key)` a tile's features' properties. A picked index counts the tiles one after the
other, in the order they were added: `tileAt(index)` gives its tile and its index there, `featureAt(index)` its feature.

## Colored by a network

Each building is joined once to the two ends of its nearest street and the cost from each; the engine then reads the
network's node values on the graphics card. The buildings recolor with the network in the same frame, at no cost.

::: code-group

```ts [TypeScript]
buildings.linkNetwork(network, maxSeconds);
buildings.setAnchors(Float32Array.from(anchors.flatMap((a) => [a.nodeA, a.nodeB, a.costA, a.costB])), tileKey);
```

```python [Python]
buildings.link_network(network, max_seconds)
flat = [x for a in anchors for x in (a["node_a"], a["node_b"], a["cost_a"], a["cost_b"])]
buildings.set_anchors(js(f"Float32Array.from({flat})"), tile_key)
```

:::

<LiveExample slug="buildings" height="440px" />
