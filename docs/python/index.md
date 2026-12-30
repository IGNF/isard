# Python

`isard-map` puts isard in Jupyter: a notebook widget (JupyterLab, Notebook, VS Code, Colab) showing the globe or a flat
map, the relief, vector tiles, 3D Tiles and the data of your frames, its layers set from Python. For the geomaticians
and data scientists who work in notebooks, beside the [QGIS plugin](../guide/qgis).

## Installation

```sh
pip install isard-map            # with geopandas: pip install "isard-map[geo]"
```

## A first map

```python
import geopandas as gpd
from isard_map import Map

m = Map(center=(2.35, 48.85), zoom=15, pitch=60, basemap="ign-plan")
m.add_circles(gpd.read_file("places.geojson"), color="#e8590c", radius=6, stroke_color="#fff", stroke_width=2)
m
```

The last line shows the map under the cell, as below: the map of the [basic example](../examples/basic)'s Python,
its options, layers and calls replayed by the widget's own script.

<LiveExample slug="python/live/basic" height="420px" />

<<< @/../examples/python/basic.py [Python]

The map is made by `Map(*, center, zoom, pitch, bearing, basemap, …, height="500px", **more)`:
its keywords are the options of [`GeoMap.create`](../api), in snake_case (`terrain={"model": "ign"}`,
`projection="globe"`, `quality="medium"`…), each typed; `more` takes another one, in snake_case or camelCase. Without
a camera it starts on all of France.

The examples show their Python beside their TypeScript and React when the widget can draw them: see
[the examples](../examples/).

Next: [layers and data](./layers), [camera and clicks](./camera), [the whole API](./api) (vector tiles, the sun,
markers, any method of the map), [how it works](./how-it-works).
