# Basemaps and relief

## Basemaps

```ts
GeoMap.create(container);                             // OpenFreeMap's Positron, worldwide
GeoMap.create(container, { basemap: 'osm-liberty' });
map.setBasemap('ign-ortho');                          // the IGN's orthophotos (France)
```

| Basemap | What it is |
|---|---|
| `'osm-positron'` (default) | [OpenFreeMap](https://openfreemap.org)'s Positron: OpenStreetMap data worldwide in light greys, quiet under your data |
| `'osm-liberty'`, `'osm-bright'` | OpenFreeMap's OSM Liberty and OSM Bright, in colour |
| `'osm-dark'` | OpenFreeMap's Dark: near black, for bright data over it (a wind's particles, lights) |
| `'ign-plan-grey'`, `'ign-plan'` | the Géoplateforme's PLAN.IGN raster tiles (WMTS, France), grey or in colour |
| `'ign-plan-grey-vector'`, `'ign-plan-vector'` | PLAN.IGN vector tiles with their MapLibre styles |
| `'ign-ortho'` | the IGN's orthophotos |
| `'none'` | the background color only |

The vector basemaps (OpenFreeMap's and PLAN.IGN's) have their tiles cut in workers and drawn by the engine, their labels
above your layers, from the glyphs of their style. OpenFreeMap is free and needs no key; Positron is the default because it
recedes: light greys, few colours and labels, so what you draw over it reads first.

The Géoplateforme's basemaps had shorter names before 0.2 (`'plan'`, `'plan-grey'`, `'ortho'`, `'plan-vector'`,
`'plan-grey-vector'`): they now throw an error naming the new one, the same with the `ign-` prefix.
All of the Géoplateforme's data (basemaps, hillshade, relief, WMTS, WMS and WFS layers) is gathered in
[Géoplateforme (IGN) data](./geoplateforme).

`hillshade` (0 to 1, default 0) adds the IGN hillshade over the basemap (France, Géoplateforme).

The attribution control credits what the map shows, as it changes: OpenFreeMap, OpenMapTiles and OpenStreetMap for
OpenFreeMap's basemaps, the IGN for the Géoplateforme's basemaps, hillshade and terrain model, the Terrain Tiles for
the worldwide relief; your own data's credits go in `attributionControl: { customAttribution }`.

### Vector tiles of your own style

A vector basemap is two layers: the areas, roads and circles of the style (and its buildings), drawn by the engine from
tiles cut in workers (`vectors()`; over the relief, its fills and lines are drawn into the ground's pages, so they lie
on the relief and composite with the hillshade, at every quality), and its labels in a symbol layer, from the glyphs of
the style. Any MapLibre style works: its legacy filters and
functions and the common expressions are evaluated, a TileJSON `url` source is resolved. The icons of its symbol layers
come from the style's `sprite` (one sprite or several with their ids, `@2x` on high-density screens): points of
interest, road shields with their numbers, one-way arrows along the roads, an icon stretched around its text
(`icon-text-fit`); their size, anchor, offset, rotation, overlaps and optional parts follow the style. Symbols along
lines are placed every `symbol-spacing`, a text following the line's bends (`line-center`: once, at its middle);
`symbol-sort-key` says which are placed first, in each tile. Not read: `text-max-angle`, `text-padding`, `icon-padding`,
and the sort keys of fills, lines and circles. Right-to-left texts (Arabic, Hebrew) are neither reordered nor their letters joined: they do not read correctly. `line-cap`, `line-join` and `line-miter-limit` are read for the whole layer, not per feature; `coalesce` keeps its first image even if the sprite lacks it; only the first vector source of a style is drawn. Not evaluated, and said in the console: `array`, `object`, `split`, `join`, `within`, `distance`, `feature-state`, `global-state`, `line-progress`, `heatmap-density`, `interpolate-oklab`, `interpolate-oklch`, the `currency` and `unit` of `number-format`. Past the source's deepest level, a style's layers of the deeper zooms show (points of interest at 17). Once the same
`vectorTiles()` raises its buildings (`vectors()` with a `fill-extrusion` layer), the labels hide
behind them, and a label in a building (a shop, a museum) stands on its roof (the style's `fill-extrusion-height`);
`labels({ occluded: true })` for buildings raised by another `vectorTiles()` of the same style. A layer of the tiles
removed (`layer.remove()`) stops following the view, the others go on.
Lines and circles drawn after the buildings (another style's, GeoJSON's) are hidden behind them too.
`vectorTiles()` takes OpenFreeMap's Positron by default (`OPENFREEMAP_STYLES`, `PLAN_STYLES` for the Géoplateforme's).

```ts
const tiles = map.vectorTiles({ style: 'https://…/style.json' });
tiles.vectors();           // the areas and roads
tiles.labels();            // the labels, kept on top

// A subset of the style on its own layer, restyled: the rivers over a flood layer
tiles.vectors({
  layers: () => false,
  extraLayers: [
    { id: 'rivers', type: 'line', 'source-layer': 'waterway', paint: { 'line-color': '#2f7fc4', 'line-width': 2 } },
  ],
});
```

The buildings of the tiles in 3D, wherever the map goes, are a `fill-extrusion` layer of `vectors()`, as in MapLibre.
A style that draws them flat (PLAN IGN's `bati_surf`) takes one of its own in `extraLayers`, style layers of the same
source drawn after the style's:

```ts
const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

plan.vectors({
  extraLayers: [
    {
      id: 'buildings',
      type: 'fill-extrusion',
      'source-layer': 'bati_surf',
      filter: ['>', ['coalesce', ['get', 'hauteur'], 0], 0], // the flat surfaces (cemeteries, sports grounds) left out
      paint: { 'fill-extrusion-color': '#e4e1d8', 'fill-extrusion-height': ['get', 'hauteur'] },
    },
  ],
});
```

See [Globe IGN](../examples/globe-ign).

`vectors()` has the workers cut the tiles in view into polygons and lines (as MapLibre does), which the engine draws on
the globe and the relief, in the style's order, each style layer over its zoom range. The fills and lines are drawn into
the ground's pages, one page a tile of the ground, at that tile's zoom: a line is about as wide as the style says there,
and narrower far away in a tilted view. The style's `fill-extrusion` layers rise into
buildings, their color, height and base height per feature, lit by the side they face, picked as the rest. Their roofs
(`roofs`) are flat by default, or as their data says (`roof:shape`: hipped, gabled, pyramidal, mansard; `roof:height`)
when the tiles have it; with `roofs: 'generated'`, a building with no roof data takes one from its outline (hipped, or
gabled if it is long, under 450 m²; a mansard under 3000 m²; flat past that, and for an outline with a courtyard).
A concave outline (an L, a T) is roofed in wings, cut where they meet, their eaves level and each wing's ridge closed by
a gable against the next; one too ragged (more than six wings) stays flat. The roof is fitted into the building's
height (at most half of it) and built over its whole outline across the tiles. With `facades: true`, their walls
show their windows (see [Buildings](../layers/buildings#facades)).

`buildings3d` puts 3D buildings in place of the style's where it has some: a 3D Tiles tileset drawn with the layer
(`batiments3d()`, the IGN's Bâtiments 3D over France, their roofs as they stand; a beta, on the IGN relief: their
heights are altitudes), the style's buildings left out where the tileset's children cover and kept elsewhere (a town
it has none of yet, abroad). Its coverage is read from its `tileset.json`, finer where a child is a tileset of its own
(a département), when a tile meets it. The labels hide behind them; `layer.buildings3d` picks them with their
attributes:

```ts
const city = tiles.vectors({ buildings3d: batiments3d() });
map.on('click', async ({ point }) => console.log((await map.pickFeature(point, { layers: [city.buildings3d] }))?.feature));
```

Over the relief, the style's fills and lines are drawn by the engine into the ground's pages, at every quality, and its
buildings and circles as geometry. A style's ground, and the buildings with the streets (which glow at night), can be
two layers:

```ts
tiles.vectors({ layers: (l) => l.type !== 'fill-extrusion' });
const city = tiles.vectors({ layers: (l) => l.type === 'fill-extrusion' || isStreet(l), buildings3d: batiments3d() });
```
They stay sharp at any zoom and pitch, are restyled without
cutting the tiles again (`setPaintProperty`, `setLayoutProperty`; the visibility, the dashes and a color the same
for every feature at once, unless the layer has a pattern, an outline color or an opacity per feature; the other
properties evaluated again in the workers), and a feature picked gives its properties and its style layer. Its tiles
follow the view, chosen again in each frame where it moved, coarser far away in a tilted view,
those leaving it kept until their replacements are there.

```ts
const tiles = map.vectorTiles();
const water = tiles.vectors({ layers: (l) => l['source-layer'] === 'water' || l['source-layer'] === 'waterway' });

await water.ready; // the style loaded, its layers drawn known (`water.getStyle().layers`)
water.setPaintProperty('water', 'fill-color', '#2f7fc4');
water.getPaintProperty('water', 'fill-color'); // '#2f7fc4' (`null` set: back to the default, undefined)
water.setLayoutProperty('waterway', 'visibility', 'none');
water.setFilter('water', ['==', ['get', 'class'], 'lake']); // the lakes alone, the tiles cut again (`null`: all)

map.on('click', async ({ point }) => {
  const feature = (await map.pickFeature(point, { layers: [water] }))?.feature; // with `layer`, `sourceLayer`
});
```

The fills' outlines (`fill-outline-color`) are drawn one pixel wide over them, the lines' ends as their `line-cap`
says, their joins as their `line-join` says (`miter` by default, bevelled past `line-miter-limit`; `bevel`, `round`)
and offset by `line-offset` (to the right of the line, each feature's own, following the zoom), and the colors and
opacities follow the camera's zoom across the tiles of every level. The patterns come from the style's sprite, as
MapLibre's: the fills' (`fill-pattern`, `background-pattern`) anchored to the world, over the relief too (the ground
under each pixel, on the globe as on the plane), and fading into the next zoom's over the last fifth of each zoom; the lines' (`line-pattern`) as tall as the line,
repeated along it; the buildings' (`fill-extrusion-pattern`) on their roofs as the fills' and along their walls. The
circle layers' points are drawn as circles facing the screen (`circle-color`, `circle-radius`, `circle-stroke-width`
and `circle-stroke-color`, their opacities, their edges fading over their `circle-blur`, each feature's own). The lines'
edges fade over their `line-blur`, and the fills and lines move
by their `fill-translate` and `line-translate` along the ground, in the map's directions or the screen's
(`*-translate-anchor`), as MapLibre moves them. The
labels stay `labels()`'s. A filter reading the zoom holds as MapLibre evaluates it, at the whole zoom
under the camera's: `['>=', ['zoom'], 15]` shows its features from zoom 15, whatever the level of the tile drawn.

A source of a PMTiles archive is named as MapLibre's PMTiles protocol does: `url: 'pmtiles://https://…/a.pmtiles'`
(or `tiles: ['pmtiles://…/{z}/{x}/{y}']`), its deepest level from the archive's header; its tiles are read by range
requests in the workers ([PMTiles](../layers/rasters#pmtiles)). `basicStyle(source, layers)` writes a plain style
for vector tiles known only by their layers' names.

```ts
map.vectorTiles({ style: { version: 8, sources: { protomaps: { type: 'vector', url: 'pmtiles://https://…/basemap.pmtiles' } }, layers } });
```

The vector tiles of a map share its workers (cores - 1, 1 to 4, created on first use): a vector tile is downloaded
and decoded once, whatever the styles or subsets drawn from it, by the vector basemap and by your own `vectorTiles()`.
Asking for another `workers` count than the map's gives those tiles workers of their own. The tiles
near the center of the view are fetched first (`fetch`'s `priority`).

<LiveExample slug="vector" height="420px" />

### Trees

`tiles.trees()` grows 3D trees on the style's woods, forests and grass (parks, gardens) from street level (zoom 15 on), the vector map
to walk through as Mapbox GL's Standard style shows it. The workers scatter them over the polygons of the vector tiles
around the view, on a jittered grid (9 m apart in woods, 25 m on grass), the same trees whenever a tile comes back;
the engine draws them in instanced draws on the relief: every one in full near the camera, simplified farther (a few
faces each, some 30 triangles instead of 100) and thinned more gently, the forest staying dense to the horizon. They are broadleaved trees or conifers by their wood's data: OpenStreetMap's `leaf_type`,
PLAN IGN's `nature` (« Forêt fermée de conifères », « mixte »…); without it, OpenMapTiles' forests a third conifers
and its other woods some, the grass of parks none. The conifers are drawn on a layer that goes with the one returned.

```ts
const tiles = map.vectorTiles();

tiles.trees(); // a low-poly tree
tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] }, spacing: (layer) => (layer.id === 'park' ? 25 : 8) });
tiles.trees({ url: '/models/oak.glb', layers: (layer) => layer.id === 'landcover_wood' }); // your own glTF, every tree
```

Trees at the points of a source that has them (a city's open data of its street trees) are drawn the same way with
`map.addTrees`: a conifer where its `leaf_type` or its genus says so (Pinus, Abies, Cedrus…), scaled to its height:

```ts
map.addTrees({ data: streetTrees, height: (p) => p.hauteurenm ?? 10 });
```

| Option | |
|---|---|
| `layers` | the fill layers trees grow on (default: woods, forests, grass; PLAN IGN's forests; not OpenMapTiles' `park`, its protected areas) |
| `spacing` | metres between trees, or a function of the style layer |
| `colors`, `url`, `data` | the trunk's and crown's colors of the default tree, or your own glTF (about 10 m high, on its origin) |
| `minZoom` | trees from this zoom on (default 15) |
| `maxTiles`, `maxTrees`, `maxInstances` | tiles around the view (9), trees in each (30000), trees drawn in full (25000; three times as many simplified) |

### Street lamps

`tiles.lamps()` lines the style's streets with street lamps from street level (zoom 16 on): the workers place them
30 m apart along each street (`spacing`), every other one on its other side, as far from its middle as its class says
(OpenMapTiles' `primary` to `service`; none along motorways, paths and railways). Their heads light up at night
(`light`, a warm white by default), as `ModelLayer.setGlow` lights any model from a height up. All of them near the
ground under the camera, fewer and fewer away from it, at most `maxInstances` drawn (15000).

```ts
tiles.lamps(); // Paris's dark green cast iron, lit at night
tiles.lamps({ spacing: 20, light: '#fff3e0' });
```

### Street furniture

`tiles.furniture()` furnishes the streets from OpenMapTiles' points of interest (zoom 16.5 on): a bus shelter at each
bus stop, waste baskets, post boxes, drinking fountains (Wallace's), bicycle racks, each where its point stands and
facing the nearest street; and benches, which the tiles do not hold, along the pedestrian streets and the paths through
the parks, gardens and lawns, facing them. The workers place them (OpenMapTiles' `poi`, `transportation` and
`landcover` layers), one instanced draw a kind, all of them near the ground under the camera and fewer away from it, at
most `maxInstances` drawn (12000). The layer returned holds the other kinds' (`companions`): removing it removes them.

```ts
tiles.furniture(); // Paris's: dark green cast iron, La Poste's yellow, glass shelters
```

## Relief

```ts
GeoMap.create(container, { terrain: true });                              // worldwide
GeoMap.create(container, { terrain: { model: 'ign', exaggeration: 1.6 } }); // France, RGE ALTI
map.setTerrain({ url: 'https://…/{z}/{x}/{y}.png', encoding: 'mapbox' });
map.setTerrain({ url: 'https://…/dem.tif' });                             // a Cloud-Optimized GeoTIFF
map.setTerrain({ url: 'https://…/n45e006.dt1' });                         // a DTED cell
map.setTerrain({ url: 'https://…/mnt.gpkg' });                            // a GeoPackage's elevations
map.setTerrain({ sources: [{ model: 'terrain-tiles' }, { model: 'ign' }] }); // composed (below)
```

The relief lifts the ground, three levels coarser than the imagery. Networks, lines, circles, labels and buildings
stand on the ground and the hills hide what lies behind them; fills and ground shaders are drawn on the ground itself.

| Model | What it is |
|---|---|
| `true`, `'terrain-tiles'` | the [Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) of AWS's open data registry: worldwide, SRTM, EU-DEM, GMTED… merged by Mapzen (30 m in most places), Terrarium PNGs decoded in the map's workers; everything below sea level raised to 0, so that the oceans stay flat: the sea floor, but also the land there (the Dead Sea's shore, polders) |
| `'ign'` | the IGN's RGE ALTI and its fill-ins (France, 1 to 5 m), raw float altitudes from the Géoplateforme's WMS |

The IGN's model gives altitudes, raised by the height of the [French geoid](#the-french-geoid) (some 45 to 50 m in
mainland France, -40 m in the Antilles) so that 3D Tiles (ellipsoidal heights) sit on the ground; `geoid: false` keeps
them as served. Other models are taken as served (`geoid: true` raises them over France too).

`url` takes altitudes of 256 × 256 tiles: a WMS `GetMap` with `{bbox}` (EPSG:3857 metres), tiles with `{z}`, `{x}`,
`{y}`, or an ArcGIS image service (a URL ending in `/ImageServer`), which the map asks for raw altitudes
(`exportImage`, `format=bsq`, its validity mask marking the no-data). They are raw 32-bit floats, or the colors of PNG
tiles with `encoding: 'terrarium'` or `'mapbox'` (Terrain-RGB), decoded in the map's workers (in the page with
`workers: false`). A Cloud-Optimized GeoTIFF (a `.tif` or `.tiff`) gives its first sample as altitudes in metres, in
any CRS (its own from its GeoTIFF keys, or `crs`): its overview of each tile's pixel size read by range requests,
decoded in the workers and reprojected by the engine, as a [raster](../layers/rasters#cloud-optimized-geotiff) is; its no-data and
the land around it take the lowest altitude of the tile. A DTED cell (`.dt0`, `.dt1`, `.dt2`: levels 0 to 2, posts
some 1 km, 90 m and 30 m apart over one degree) is read whole on first use and each tile sampled from it, its voids
and the land around its degree left to the sources before it; several cells are several `sources`. A
[GeoPackage](../layers/rasters#geopackage) (`.gpkg`) gives its first table of elevations. A file dropped on the page has no extension in its `blob:` URL: `format: 'cog'`, `'dted'` or `'geopackage'` says what it is. `attribution` credits a
relief given by its `url` (HTML, in the credits while it is on). On the Moon and Mars, `terrain: true` takes NASA's models (see
[below](#relief-of-the-moon-and-mars)).

### The French geoid

The geoid's height above the ellipsoid (`map.geoidHeight([lon, lat])`, and what raises the IGN's relief, the 3D Tiles,
point clouds and panoramas in altitudes) is read from the IGN's grids, in the PROJ data (Licence Ouverte), one for
each territory and the datum of its altitudes, those of the RGE ALTI. They are embedded in the engine, a few nodes of
each kept, each node as its difference from its neighbours (24 KB in all):

| Territory | Grid (PROJ) | Altitudes | Kept nodes | Within, of the full grid |
|---|---|---|---|---|
| Mainland France | `fr_ign_RAF20` | NGF-IGN69 | every 4th (8′ × 6′) | 0.33 m |
| Corsica | `fr_ign_RAC23` | NGF-IGN78 | all (2′ × 1.5′) | 0.01 m |
| Guadeloupe | `fr_ign_RAGTBT2016` | IGN 1988 | every 6th (0.036°) | 0.06 m |
| La Désirade, Les Saintes, Marie-Galante | `fr_ign_RALD2016`, `fr_ign_RALS2016`, `fr_ign_RAMG2016` | their own (IGN 2008 LD, IGN 1988 LS, IGN 1988 MG) | every 5th to 7th | 0.05 m |
| Saint-Martin, Saint-Barthélemy | `fr_ign_gg10_smv2`, `fr_ign_gg10_sbv2` | IGN 1988 SM, IGN 1988 SB | every 4th, every 3rd | 0.03 m, 0.07 m |
| Martinique | `fr_ign_RAMART2016` | IGN 1987 | every 6th (0.036°) | 0.08 m |
| French Guiana | `fr_ign_ggguy15` | NGG 1977 | every 6th (0.1°) | 0.1 m |
| Réunion | `fr_ign_RAR07_bl` | IGN 1989 | all (0.01°) | 0.005 m |
| Mayotte | `fr_ign_ggm04v1` | SHOM 1953 | all (0.045°) | 0.005 m |
| Saint Pierre and Miquelon | `fr_ign_RASPM2018` | Danger 1950 | every 8th (0.027°) | 0.08 m |

The geoid is bilinear between the kept nodes; the full grids are themselves given by the IGN to a few centimetres.
Past the edge of a grid, its edge holds over 1° (the coasts), then fades to 0 over 3°; between grids in reach
of each other (the Antilles), those in reach are blended by their distance, and the islands' own grids are laid over
the mainland's, Guadeloupe's and Saint-Martin's, faded in at their edge (at sea): the surface has no step anywhere. Away from France
(and in French Polynesia, New Caledonia, the TAAF, which have no grid here) the height is 0: altitudes there are taken
as heights above the ellipsoid. The grids are made again from PROJ's data by `bun scripts/dev/geoid.ts`. The same grids
raise a file's altitudes before the map, or lower its heights, with the command line (`isard heights`, GeoJSON or a
GeoTIFF: [data prepared before the map](./prepare#heights)).

### A relief of several sources

`sources` composes several reliefs in order, each laid over those before it where it has altitudes: a finer model over
an area, a bathymetry under the land, a pit dug, a project's earthworks over the current ground.

```ts
map.setTerrain({
  sources: [
    { model: 'terrain-tiles' },                     // worldwide
    { model: 'ign' },                               // France, where it has altitudes
    { url: 'https://…/project.tif', bounds: [6.1, 45.1, 6.2, 45.2] }, // a project within its box
    { height: 12, mode: 'subtract', mask: pit },    // 12 m dug within a GeoJSON polygon
  ],
});
```

Each source is a model, a `url` (as above: tiles, a WMS, an image service, a COG, a DTED cell, a GeoPackage) or a constant `height`. `bounds`
(west, south, east, north in degrees) and `mask` (a GeoJSON polygon or multipolygon, its holes left out) keep it to an
area; `mode` lays its altitudes (`'replace'`, the default) or adds or subtracts its values (`'add'`, `'subtract'`: a
height, a depth). A source where it has no altitudes (no-data, outside its coverage) leaves those before it. Its
`maxZoom` is its finest level: finer tiles interpolate its tiles of that level.

The sources compose in the tiles of the relief, before the ground is drawn: every layer standing on it, the fills and
ground shaders draped over it, and `elevationAt`, follow the composed surface. The geoid raises them all if one of them
is the IGN's model (`geoid` decides it for all), so that there is no step at the edge of the French one. The credits are
those of every model.

## Sky and fog

A tilted camera sees the horizon: `atmosphere` draws a sky over the plane and fades the ground into fog, after
MapLibre's `setSky`.

```ts
map.setAtmosphere({ skyColor: '#9cc7ec', horizonColor: '#e8f1f8', fogColor: '#f2f5f8', fogGroundBlend: 0.6 });
map.setMaxPitch(78);
```

What is left out takes isard's own defaults, those written above with `skyHorizonBlend: 0.6` and `horizonFogBlend: 0.7`.
MapLibre's are `#88C6FC`, `#ffffff`, `#ffffff`, a `skyHorizonBlend` of 0.8 and a `fogGroundBlend` of 0.5: write them
out to keep a sky made for MapLibre. `horizonFogBlend` has isard's own meaning, how slowly the horizon
turns into the fog below it: MapLibre's `horizon-fog-blend` mixes the two colors, its value does not carry over.

On the globe, stars and an atmosphere halo surround the Earth (`sky: false` to turn them off).

## Sun and shadows

`setSun` (or the `sun` option) lights the scene with the sun: buildings, trees, models, 3D Tiles and the relief cast
their shadows on the ground and on one another, and the walls turned away from it fall in their own shade; the
labels stay over the shadows. Its light takes the color of its altitude, nearly white high up, golden under 15°,
orange at the horizon, and the shadows the sky's bluer light; they soften far from the camera. The sun stands where it is at a date over the map's center (`sunPosition` gives its
azimuth and altitude anywhere), or where you put it.

```ts
map.setSun({ date: new Date('2026-06-21T07:30:00Z') }); // a summer morning over the map's center
map.setSun({ azimuth: 135, altitude: 35, opacity: 0.5 }); // south-east, 35° up; darker shadows
map.setSun(undefined); // no shadows
```

The shadows cover the ground around the view's center and fade out away from it (the sun's depth map follows the
camera); what the map did not load for its view casts none. They cost two more depth passes of the solid scene each
frame.

As the sun sets, the night falls (from 6° above the horizon to 6° under it; `night`, 0 to 1, sets it by hand): the
scene, the sky included, is tinted in the blue of the night, the shadows fade, the ground darker where the buildings
around hide the sky (the streets and courtyards under the roofs, the foot of the walls), and the lights come on over
the tint:
the windows of the buildings, floor by floor (the same ones from frame to frame; those of `vectors()`), and the streets of `vectors()`, glowing (the line layers whose id names a road, not its casing, a
railway, a path or a tunnel; `streets` chooses them for another style). The landmarks of `vectors()` (a building
holding a theatre, a museum, a church, a castle, a monument or a town hall among the tiles' points of interest) have no
office windows: at night they are floodlit, a warm light from the foot of their walls fading up them. The labels stay
over all of it, their dark texts on light halos turned light on dark ones.

```ts
map.setSun({ date: new Date('2026-06-21T21:30:00Z') }); // 23:30 in Paris: the night
map.setSun({ azimuth: 300, altitude: 20, night: 0.6 }); // a dusk set by hand
tiles.vectors({ streets: (layer) => layer['source-layer'] === 'transportation' }); // the streets that glow
```

See [A 3D vector map](../examples/vector-3d) (a summer evening) and [Paris by night](../examples/vector-night) (a clock through
the day).

<LiveExample slug="relief" height="420px" />

## The Moon, Mars and other bodies

```ts
const map = await GeoMap.create(container, { body: 'moon', center: [23.47, 0.67], zoom: 1.2 });
map.addRaster({
  url: 'https://trek.nasa.gov/tiles/Moon/EQ/LRO_WAC_Mosaic_Global_303ppd_v02/1.0.0/default/default028mm/{z}/{y}/{x}.jpg',
  grid: 'equirectangular',
  maxZoom: 8,
});
```

`body` sets what the map is drawn on, at its creation: `'earth'` (WGS 84, the default), `'moon'` (a sphere of
1 737 400 m), `'mars'` (a sphere of 3 396 190 m, its equatorial radius) or any ellipsoid,
`{ radius, flattening, atmosphere, color }` (equatorial radius in metres, flattening 0 for a sphere, its atmosphere,
the color of the globe past the tiles). Zoom levels keep their meaning on screen, the Web Mercator tile pyramid, and
longitudes and latitudes are the body's own (on the Moon, the mean Earth frame: longitude 0 faces the Earth; on Mars,
planetocentric latitudes and longitudes east from -180° to 180°, those of NASA's and the USGS's mosaics). What is measured in
metres follows the body: the scale between zoom levels and the ground, the relief, the buildings, the volumes' circles
and corridors. 3D Tiles are placed on the Earth's ellipsoid (WGS 84), whatever the body.

Off the Earth, the map has none of the Earth's defaults: no basemap, no credits (add the imagery's with
`attributionControl: { customAttribution }`), a black background, and no halo around a body without an
atmosphere (the stars stay, `sky: false` hides them). The relief's altitudes are taken as served (no geoid). The
planetary services mostly serve tiles in longitudes and latitudes: `grid: 'equirectangular'` reprojects them in the
page (see [rasters](../layers/rasters#equirectangular-tiles)).

<LiveExample slug="moon" height="460px" />

```ts
const map = await GeoMap.create(container, { body: 'mars', center: [-80, 0], zoom: 1.2 });
map.addRaster({
  url: 'https://trek.nasa.gov/tiles/Mars/EQ/Mars_Viking_MDIM21_ClrMosaic_global_232m/1.0.0/default/default028mm/{z}/{y}/{x}.jpg',
  grid: 'equirectangular',
  maxZoom: 7,
});
```

An atmosphere draws a halo around the globe: `atmosphere: true` is the Earth's light blue, a CSS color another one, its
alpha the halo's strength (Mars: `'rgba(232, 168, 120, 0.6)'`, a faint butterscotch of dust), false none (the default
of a body of your own). Mars is a sphere rather than its IAU ellipsoid (flattening 1/170): its mosaics and landing
sites give planetocentric latitudes, which an ellipsoid would read as geodetic ones, up to 0.33° (20 km) apart; on a
sphere both agree. A body of your own with its `flattening` takes geodetic latitudes, as WGS 84 does.

<LiveExample slug="mars" height="460px" />

### Relief of the Moon and Mars

```ts
const map = await GeoMap.create(container, {
  body: 'mars',
  center: [-133.6, 15.6],
  zoom: 6.3,
  pitch: 66,
  terrain: true,
});
```

`terrain: true` lifts the ground by NASA's terrain models, from the image services of its Moon and Mars Trek (ArcGIS,
CORS open, public domain): on the Moon, LOLA's global model (128 pixels per degree, 237 m, heights above the sphere of
1 737 400 m); on Mars, MOLA's (128 and 64 pixels per degree merged, 463 m, above the areoid). They are asked for raw
32-bit floats directly in the body's Mercator (a Mercator on its sphere, given in WKT), so that nothing is reprojected
in the page, finest at level 8. `exaggeration` and `maxZoom` apply as on the Earth; another model is a `url`: a
`/ImageServer` of the body (Trek serves the Mercury, Vesta or Ceres ones), or tiles whose `{bbox}` is in the body's
Mercator metres (its half circumference, π × radius, at the edges of the world).

The relief of a body sets what may rise into view: `BodyOptions.relief`, the lowest and highest altitudes of its ground
(the Moon: -9.2 to 10.8 km, the South Pole-Aitken basin to the Selenean summit; Mars: -8.3 to 21.3 km, Hellas to
Olympus Mons; the Earth: -450 m to 8.9 km, the Dead Sea to Everest; ±1 % of the radius for a body of your own). It bounds the layers in view, the heights draped fills span, what
counts as no-data (below it), the horizon of the globe; and since 20 km of relief show from much further away on a body
of a few thousand kilometres, the relief starts at a coarser level than on the Earth (3 on the Moon and Mars, 6 on the Earth). The examples fly to Tycho and Copernicus, Olympus Mons and Valles Marineris (`#tycho`, `#olympus-mons`… in
their URL). There is no hillshade computed from the relief: the mosaics carry the Sun's own shading, and Trek's shaded
reliefs can be added with `addRaster` like any equirectangular layer.
