# Reference

<!-- Made by packages/python/scripts/reference.py from the package's docstrings: not to edit -->

The `isard-map` package (2.38.1): what it defines itself. Every other method of isard's map and of the objects it gives is called as [the whole API](./api) says, by its name in snake_case.

## `Map(center=(2.35, 46.6), zoom=5, pitch=0, bearing=0, basemap=None, height='500px', **more)`

`basemap`: a name of isard's (`'ign-plan'`, `'ign-ortho'`, `'osm-liberty'`…); `more`: other options of
`GeoMap.create` (`terrain`, `projection`, `sun`, `quality`…), in snake_case or camelCase

| Trait | |
|---|---|
| `options` | The map's options at its creation (`GeoMapOptions` of isard, in camelCase): set by the constructor |
| `layers` | The map's layers, the last on top: `map.add`'s options with an `id` (set them with `add_…`, `remove`) |
| `camera` | Where the map stopped last (read only): `center`, `zoom`, `pitch`, `bearing` |
| `height` | The height of the map in the notebook (CSS) |

### `add(type, data=None, id=None, **settings)`

Adds a layer of a kind of `map.add` (`'circles'`, `'lines'`, `'fills'`, `'extrusions'`, `'tiles3d'`,
`'models'`…) with its options; its id, given or made, is returned. A layer of the same id is replaced.

### `add_extrusions(data, **style)`

Polygons raised: `height` (metres, or `prop("hauteur", 6)` from each feature), `base`, `color`, `roof`

### `add_tiles3d(url, **style)`

A 3D Tiles tileset (`tileset.json`): `max_screen_space_error`, `opacity`

### `set_data(id, data)`

A layer's data, given anew (the layer kept, its data set in place)

### `remove(id)`

Takes a layer away

### `fly_to(center=None, duration=None, **camera)`

A flight to a camera (`center`, `zoom`, `pitch`, `bearing`), zooming out on its way

### `ease_to(center=None, duration=None, **camera)`

An animated move to a camera, in `duration` milliseconds

### `set_camera(center=None, **camera)`

Moves the camera at once

### `m.js`

isard's map itself, as a handle: its methods that the widget defines under the same name
(`m.js.add_extrusions(...)` answers the layer's handle) and its properties
(`m.js.set("hover_picking", {"layers": [layer], "radius": 4})`)

### `new(name, *args, **kwargs)`

One of isard's classes made in the page: `m.new("Marker", draggable=True).set_lon_lat(...).add_to(m)`

### `module(name)`

An entry point of isard, its functions called in the page: `m.module("isard/geoplateforme").batiments3d()`

### `on_click(callback)`

Calls `callback` with each click: `point` (pixels), `lon_lat`, and `feature` (its layer's `layer` id and
`properties`) when one of the layers is under it

### `add_circles(data, color=unset, radius=unset, stroke_color=unset, stroke_width=unset, blur=unset, alignment=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, **more)`

Discs from GeoJSON points, styled per feature

color: CSS color (default `#000`)
radius: CSS pixels (default 5)
stroke_color: The stroke's CSS color (default `#fff`)
stroke_width: CSS pixels (default 0)
blur: The share of the circle, its stroke included, its edge fades over, 0 to 1 (MapLibre's `circle-blur`): 0
    sharp, 1 opaque at its center only, a glow; the fill fades into the stroke over the same width (default 0)
alignment: `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
    `circle-pitch-alignment`)
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs

### `add_fills(data, color=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, **more)`

Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground

color: CSS color (default `#000`)
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs

### `add_lines(data, color=unset, width=unset, dash=unset, opacity=unset, min_zoom=unset, max_zoom=unset, visible=unset, filter=unset, time=unset, ramp=unset, altitude_reference=unset, **more)`

Lines from GeoJSON (line strings, and polygon outlines), styled per feature

color: CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`)
width: CSS pixels (default 1)
dash: Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid
opacity: Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
min_zoom: Zooms the layer shows in: from `min_zoom` (included) to `max_zoom` (excluded)
max_zoom: The zoom the layer stops showing at (excluded)
visible: Whether the layer shows at all
filter: Features drawn; the others hidden (default all)
time: The features shown at the map's time only, by the dates of their properties (default all, whatever the
    time)
ramp: Colors of the values given by `set_values`: a feature with a value takes its color here, the others keep
    theirs
altitude_reference: Lines in space: each point at its third coordinate, metres above the ground (`'ground'`)
    or above the sea (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from
    a roof to the street, a flight path, a cable). Without it, the lines lie on the ground (their third
    coordinates left out)

### `set_min_zoom(min_zoom)`

Lowest zoom the camera goes down to (default 0)

### `get_min_zoom()`

Lowest zoom the camera goes down to (default 0): the map's, as a handle (`then=` gives it as plain data)

### `set_max_zoom(max_zoom)`

Highest zoom the camera goes up to (default 22)

### `get_max_zoom()`

Highest zoom the camera goes up to (default 22): the map's, as a handle (`then=` gives it as plain data)

### `set_max_pitch(max_pitch)`

Highest pitch, degrees, up to 85 (default 70)

### `get_max_pitch()`

Highest pitch, degrees, up to 85 (default 70): the map's, as a handle (`then=` gives it as plain data)

### `set_background(background)`

Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth)

### `m.<any_method>(*args, then=None, **options)`

Any other method of isard's map (`GeoMap`), by its name in snake_case: `m.vector_tiles(style=...)`,
`m.set_sun(date=...)`, `m.add_flow(...)`. It answers the handle of what the method gives; `then=fn` gives
`fn` that as plain data once the page has answered

## Functions

### `prop(name, default=None)`

An option read from each feature's properties: `height=prop("hauteur", 6)`, `default` where a feature has none

### `js(code)`

A JavaScript expression run in the page, `isard` and `map` in its scope: a filter of style layers
(`js("(l) => l.type === 'fill-extrusion'")`), a callback

### `ref(path)`

One of isard's exports: `ref("isStreet")`, `ref("OPENFREEMAP_STYLES.liberty")`,
`ref("isard/geoplateforme:batiments3d")`

### `geoplateforme_wfs(type_name, bbox, count=50000, srs_name='EPSG:4326')`

The features of a Géoplateforme WFS layer within `bbox` (west, south, east, north, degrees), as a GeoDataFrame:
`geoplateforme_wfs("BDTOPO_V3:batiment", (2.41, 48.84, 2.43, 48.85))`. At most `count` features, asked for 5000 at
a time; `srs_name` the CRS of their coordinates (`"EPSG:2154"`: Lambert-93, the frame's `crs`). The type names
are those of its capabilities (BD TOPO, ADMIN EXPRESS…). Needs geopandas.

### `ogc_features(url, collection, bbox=None, filter=None, filter_lang='cql2-text', crs=None, properties=None, count=10000, page_size=1000)`

The features of a collection of an OGC API - Features service (`url` its landing page) as a GeoDataFrame:
`ogc_features("https://ogc-api.nrw.de/lika/v1", "verwaltungseinheit", filter="ueboname = 'Kleve'")`. `bbox` (west,
south, east, north, degrees) and `filter` (CQL2, Part 3) select them; `crs` (a URI, Part 2) the CRS of their
coordinates, the frame's `crs`. At most `count` features, the pages followed by their `next` links. Needs
geopandas.

### `to_geojson(data)`

A layer's data as GeoJSON: a dict as it is, a JSON string read, anything with `__geo_interface__` (a
GeoDataFrame, a GeoSeries, a shapely geometry) taken through it, a frame with a CRS first brought to WGS 84.

## Handles

An object of the page: what a call gave (a layer, a vector tile source, a marker), kept under its handle

### `get(name)`

A property of the object, as a handle: `model.get("storeys").at(0).load()`

### `set(name, value)`

Sets a property of the object: `m.js.set("hover_picking", {"layers": [layer]})`

### `value(then)`

The object as plain data (numbers, strings, lists and dicts, its functions left out), given to `then` once
the page has answered: `model.get("place").value(then=lambda place: print(place["elevation"]))`
