# isard-map

[isard](https://github.com/IGNF/isard), the IGN's WebGPU map engine, in Jupyter: a notebook widget (JupyterLab,
Notebook, VS Code, Colab) showing the globe or a flat map, the relief, vector tiles, 3D Tiles and the data of your
frames, its layers set from Python.

```sh
pip install isard-map            # geopandas too: pip install "isard-map[geo]"
```

```python
import geopandas as gpd
from isard_map import Map

m = Map(center=(2.35, 48.85), zoom=15, pitch=60, basemap="ign-plan")
m.add_circles(gpd.read_file("places.geojson"), color="#e8590c", radius=6, stroke_color="#fff", stroke_width=2)
m
```

## The map

`Map(*, center, zoom, pitch, bearing, basemap, …, height="500px", **more)`: its keywords are the options of isard's
`GeoMap.create`, in snake_case (`terrain={"model": "ign"}`, `projection="globe"`, `quality="medium"`…), each typed;
`more` takes another one, in snake_case or camelCase. Without a camera it starts on all of France.
`m.camera` tells where the map stopped last.

## Layers

`m.add(type, data=None, id=None, **options)` adds a layer of isard's `map.add` (`"circles"`, `"lines"`, `"fills"`,
`"extrusions"`, `"tiles3d"`, `"models"`…) and returns its id; the same id replaces it. `data` is GeoJSON: a dict, a
JSON string, or anything with `__geo_interface__` (a GeoDataFrame, a GeoSeries, a shapely geometry), a frame with a
CRS brought to WGS 84 first. Shortcuts: `add_circles`, `add_lines`, `add_fills`, `add_extrusions`, `add_tiles3d`.
The map's other layers (`add_raster`, `add_models`, `add_point_cloud`…) are added in the page, their handle returned.
Every shortcut's options are typed keywords, made from the Rust declarations.
`m.set_data(id, data)` sets a layer's data anew (in place on the map), `m.remove(id)` takes it away.

```python
m.add_extrusions(buildings, height=prop("hauteur", 6), color="#d0d0d0")  # from isard_map import prop
m.add_tiles3d("https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json")
```

## Camera and clicks

`m.fly_to(center, zoom=…, pitch=…, bearing=…, duration=…)`, `m.ease_to(…)`, `m.set_camera(…)`,
`m.fit_bounds(box, padding=…, pitch=…, fly=…)`: the options as keywords, made from the Rust declarations.
`m.on_click(callback)`: each click as `{"point", "lon_lat", "feature"}`, `feature` (its layer's id and properties)
when one of the layers is under it.

## How it works

The widget ([anywidget](https://anywidget.dev)) runs the map in the notebook's page, driven by messages (`js/page.ts`):
isard itself is loaded from jsDelivr (the version this package was made for), so the notebook needs the
network. The layers are sent as JSON when they change; a change of their data alone is set in place.

## Develop

```sh
uv sync && uv run pytest        # in packages/python
bun scripts/build-widget.ts     # the widget's script (src/isard_map/static/widget.js), from js/widget.ts
```

MIT licence.
