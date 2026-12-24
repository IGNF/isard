# Layers and data

`m.add(type, data=None, id=None, **options)` adds a layer of [`map.add`](../layers/) (`"circles"`, `"lines"`,
`"fills"`, `"extrusions"`, `"tiles3d"`, `"models"`…) with its options in snake_case or camelCase, and returns its id;
a layer of the same id is replaced. With data the page holds (a handle), the layer is made there and its handle
returned. The last added is on top.

```python
m.add_circles(stops, color="#e8590c", radius=6)
m.add_extrusions(buildings, height=prop("hauteur", 6), color="#d0d0d0")
m.add_tiles3d("https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json")
m.add("models", url="https://example.org/turbine.glb", instances=[{"lonLat": [2.8, 44.18], "heading": 225}])
```

Shortcuts: `add_circles`, `add_lines`, `add_fills`, `add_extrusions`, `add_tiles3d`. The map's other layers
(`add_raster`, `add_models`, `add_point_cloud`, `add_network`, `add_flow`, `add_video`…) are made in the page and
answer their handle; their options may also be given whole by position (`m.add_raster(wmts)`). Every shortcut's
options are typed keywords, made from the Rust declarations (see the [reference](./reference)).

## The data

`data` is GeoJSON: a dict, a JSON string, or anything with `__geo_interface__`: a GeoDataFrame, a GeoSeries, a shapely
geometry. A frame with a CRS is brought to WGS 84 first (`to_crs(4326)`), so a frame in Lambert-93 shows where it
should.

```python
m.set_data(key, frame[frame.year == 2026])   # the layer kept, its data set again in place
m.remove(key)
```

## Options from the properties

A layer's options are plain values (a color, a width, a ramp of stops), sent as JSON. An option read from each
feature's properties is `prop(name, default)` (`from isard_map import prop`): a building's height from its column,
a circle's color or radius from its own, `default` where a feature has none. The page makes it the function of the
properties the TypeScript API takes.
