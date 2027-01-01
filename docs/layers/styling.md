# Styling features

The style of the feature layers (lines, circles, fills, labels, buildings) is given once, evaluated per feature when
the data or the style change, and kept by the engine in textures: restyling, recoloring and filtering thousands of
features never touches their geometry.

## Style values

A value is a constant, zoom stops, or a function of the feature returning either.

::: code-group

```ts [TypeScript]
map.addLines({
  data: rivers,
  color: (p) => (p.intermittent ? '#8fb8de' : '#2f7fc4'), // a function of the properties (and the index)
  width: [[8, 1], [13, 2], [17, 5]],                  // zoom stops: linear in between, constant outside
  opacity: 0.9,                                       // a constant
});
```

```python [Python]
m.add_lines(
    rivers,
    color=js("(p) => (p.intermittent ? '#8fb8de' : '#2f7fc4')"),  # a function of the properties (and the index)
    width=[[8, 1], [13, 2], [17, 5]],                 # zoom stops: linear in between, constant outside
    opacity=0.9,                                      # a constant
)
```

:::

Zoom stops are `[[zoom, value], …]` in increasing zooms, up to four (more are resampled), as MapLibre's
`["interpolate", ["linear"], ["zoom"], …]`. Colors are CSS strings (`#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, a name as `red`); a
color that is not one is refused with an error, one a function gives for a feature is drawn as the default, said once in
the console.
A per-feature value can also be a MapLibre expression of the properties (`["get", "color"]`): see
[styles as expressions](./features#styles-as-expressions). The colors and sizes are per feature; the layer-wide
settings below (`opacity` among them) are one for the layer.

## Values and ramps

A ramp colors a value per feature, set at any time in one call: one texture upload, whatever the number of features.

::: code-group

```ts [TypeScript]
const gauges = map.addCircles({
  data,
  radius: 7,
  ramp: [[0, '#3a9d5d'], [0.5, '#e8b729'], [0.75, '#f07d22'], [0.9, '#d7301f']],
});
gauges.setValues(Float32Array.from(readings)); // NaN: the feature keeps its own color
```

```python [Python]
gauges = m.add_circles(
    data,
    radius=7,
    ramp=[[0, "#3a9d5d"], [0.5, "#e8b729"], [0.75, "#f07d22"], [0.9, "#d7301f"]],
    values=readings,  # a column, a list: NaN, the feature keeps its own color
)
```

:::

## Layer-wide settings

| Setting | |
|---|---|
| `opacity` | a number or zoom stops: a layer fading in past a zoom |
| `minZoom`, `maxZoom` | the zooms it shows in (from `minZoom` included to `maxZoom` excluded) |
| `visible` | shown or not (`layer.setVisible(b)`) |
| `filter` | a predicate on the properties, or a MapLibre filter expression: the others are hidden (`layer.setFilter(fn)`), one texture upload |
| `time` | `{ start, end }`, the properties holding the dates a feature stands from and until: only those standing at the map's time are shown (`setTime`, `play`) |
| `ramp` | the colors of the values given by `setValues` (above) |

## Data

`setData(data)` replaces the features: a FeatureCollection, an array of features, or one feature; for lines, circles
and fills a [GeoArrow table](./features#geoarrow-tables) too. With the same number of features only the geometry is
sent again; the route of a trip can change at every mouse move. On lines, circles, fills and volumes, `featureAt(i)`
gives a feature by its index (the one picking returns), `toGeoJson()` the layer's features as a FeatureCollection in
longitudes and latitudes.
