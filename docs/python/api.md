# The whole API

Beyond its layers of data, the widget reaches all of isard's API: a method of the map in snake_case (`m.vector_tiles`,
`m.set_sun`, `m.add_flow`, `m.set_swipe`…) runs in the page and answers a **handle** of what it gave, whose methods are
called the same way. Keyword arguments make one options object, after the positional ones.

```python
import datetime
from isard_map import Map, ref

m = Map(center=(2.3376, 48.8606), zoom=16.2, pitch=65, bearing=30, basemap="none",
        sun={"date": datetime.datetime(2026, 6, 21, 17, 15)})

tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))   # a VectorTiles of the page
city = tiles.vectors(roofs="generated")                          # its layer of geometry
city.set_paint_property("building-3d", "fill-extrusion-opacity", 1)
tiles.trees()
tiles.labels()
m
```

The calls are messages, sent in order once the map is shown: they do not wait for their answer. They are kept, and
run again in each new view of the map (the cell run again, `m` shown in another one, the page reloaded). What a call gives
back reaches a function given as `then` (as plain data: numbers, strings, lists, dicts):

```python
m.altitude_above_sea([6.8652, 45.8326], then=lambda metres: print(f"{metres:.0f} m"))
```

## Classes and entry points

```python
marker = m.new("Marker", draggable=True).set_lon_lat([2.4358, 48.8427]).add_to(m)
roofs = m.module("isard/geoplateforme").batiments3d(color="#d0d0d0")
city = tiles.vectors(buildings3d=roofs)           # a handle given as an argument
```

`m.new(name, …)` makes one of isard's classes (`Marker`, `Popup`, `NavigationControl`, `Panel`…, those of `isard/ui` included), `m.module(entry)`
calls the functions of an entry point (`isard`, `isard/ui`, `isard/geoplateforme`, `isard/formats`, `isard/projections`, `isard/military`).

## What the arguments can be

| Python | In the page |
|---|---|
| numbers, strings, lists, dicts | the same (the keys of options in camelCase) |
| `m`, a handle | the map, the object it names |
| a GeoDataFrame, shapely, `__geo_interface__` | GeoJSON in longitudes and latitudes |
| a column, a NumPy array | a list (NaN: none) |
| `datetime` | a `Date`; without a time zone, it is taken in UTC, not in local time: `datetime(2026, 6, 21, 17, 15, tzinfo=ZoneInfo("Europe/Paris"))` for the time in Paris |
| `bytes` | a `Uint8Array` (a local file: `path.read_bytes()`) |
| a function | a callback: `m.on("click", fn)` calls `fn` with the event as plain data |
| `ref("isStreet")`, `ref("isard/geoplateforme:batiments3d")` | one of isard's exports |
| `js("(l) => l.type === 'fill-extrusion'")` | a JavaScript expression, `isard` and `map` in its scope |
| `prop("hauteur", 6)` | a function of each feature's properties |

`js` is for what has to run in the page at each frame or feature (a filter of style layers, a color of each
feature): your own code, as a notebook runs it.

## Reading the TypeScript reference

The [API reference](../reference/) and the [layers](../layers/) pages are written for TypeScript; they read for
Python with a few rules:

| TypeScript | Python |
|---|---|
| `map.vectorTiles({ style })` | `m.vector_tiles(style=...)`: the name in snake_case, the options object as keyword arguments |
| `{ strokeWidth: 2, maxScreenSpaceError: 8 }` | `stroke_width=2, max_screen_space_error=8` (camelCase works too) |
| `const tiles = …; tiles.vectors(…)` | `tiles = …; tiles.vectors(…)`: what a method gives is a handle |
| `(p) => p.hauteur ?? 6` | `prop("hauteur", 6)`; a longer function: `js("(p) => …")` |
| `OPENFREEMAP_STYLES.liberty`, `isStreet` | `ref("OPENFREEMAP_STYLES.liberty")`, `ref("isStreet")` |
| `new Marker({ draggable: true })` | `m.new("Marker", draggable=True)` |
| `const height = map.elevationAt(…)`, `await map.pick(…)`: a value back | `m.elevation_at(…, then=fn)`, `m.pick(…, then=fn)`: `fn` gets it once the page has answered |
| `map.on('click', (e) => …)` | `m.on("click", fn)`: `fn` gets the event as plain data |
| `new Date(…)` (local time) | `datetime(…)` (UTC without a `tzinfo`) |

The layers' pages show their code in both. What the package defines itself (`Map`, `add_circles`,
`geoplateforme_wfs`, `ogc_features`…) is in its [reference](./reference).
