# Layers in React

`<Layer>` takes a layer as [`map.add`](../layers/#from-a-configuration) does: its `type` and the options of its `add…`
method.

Live: [GeoJSON layers](../examples/geojson).

```tsx
<Layer type="raster" url="https://…/{z}/{x}/{y}.png" opacity={0.6} />
<Layer type="extrusions" data={buildings} height={(p) => p.hauteur ?? 6} color="#e4e1d8" />
<Layer type="tiles3d" {...batiments3d()} />
```

## Updates

A layer is created when its component mounts, removed when it unmounts. In between, a change of its props updates it
by the least it needs:

| What changed | |
|---|---|
| `data` (GeoJSON, or a GeoArrow table for lines, circles and fills) | `setData`: the features sent again, the layer kept |
| `values` (a `Float32Array`, one per feature or node) | `setValues`: the layer colored by its `ramp` |
| `filter` | `setFilter`: the features shown, nothing else sent again |
| its style (`color`, `width`, `opacity`, `visible`…) | `setStyle`, the changed keys only |
| `instances` and `animation` of models, `drape` of 3D Tiles, extrusions and models, `facades` of 3D Tiles, `mask` of a raster, `uniforms` and `textures` of a ground or shader layer, `attributes`, `indices`, `vertices`, `instances`, `anchor` and `altitude` of a shader layer, `costs` and `edgeWidths` of a network, `field`, `fields`, `time` and `playing` of a flow | their own setters |
| what is set at creation (`url`, `grid`, `geoid`, `nodes`, `code`…), a key taken away, the `type` | the layer made anew, in its place |

Props are compared by identity: data, arrays and functions made anew at each render are sent again at each render.
Keep them in a state or a memo:

```tsx
const data = useMemo(() => toGeoJson(rows), [rows]);
const color = useCallback((p: Station) => (p.open ? '#2a9d8f' : '#999'), []);
<Layer type="circles" data={data} color={color} />
```

## Order

The layers of the components are drawn in the order they are declared, the first one at the bottom (under the labels
of a vector basemap), even when one comes later than another (a `<Geometry>` once its tiles are there, a layer once its
data): its place is taken when it first renders. A component mounted later (shown by a state) goes on top. `order`
places them otherwise, from the bottom up, whenever they mount:

Live: [Lambert-93 data](../examples/lambert93).

```tsx
<Layer type="fills" data={areas} order={0} />
{showRoutes && <Layer type="lines" data={routes} order={1} />} {/* above the fills, mounted after or before */}
```

## Types

The properties of the features are inferred from the data or from the style functions, and the handle from the
`type`:

```tsx
interface Building { hauteur: number | null }

<Layer type="extrusions" data={buildings} height={(p: Building) => p.hauteur ?? 6} onLayer={(layer) => …} />
// layer: ExtrusionLayer<Building>
```

## Lines in space

`altitudeReference` (`'ground'` or `'sea'`) stands the lines' points at their third coordinate, the line drawn in the
scene's depth: declared after the buildings or 3D Tiles, it is hidden by those in front of it. The option is the
layer's at its creation: changed, the layer is made again.

```tsx
<VectorTiles style={OPENFREEMAP_STYLES.liberty}>
  <Geometry buildings3d={batiments3d()} />
</VectorTiles>
<Layer type="lines" data={measured} color="#ffcc33" width={4} altitudeReference="ground" />
```

See [Measure](../examples/measure), its React version.

## The handle

The ref, or `onLayer`, gives the layer's handle, typed by its `type`, for what is not a prop (`setValues` of a network, `featureAt` of 3D
Tiles, `ready`); a layer made anew gives its new handle:

Live: [Travel times on hover](../examples/network).

```tsx
const network = useRef<NetworkLayer>(undefined);
<Layer ref={network} type="network" nodes={nodes} edges={edges} />
useMapEvent('hover', (e) => network.current?.setValues(times(e.lonLat)));
```

## Vector tiles

`<VectorTiles>` holds the vector tiles of a MapLibre style (`map.vectorTiles`, see
[Basemaps and relief](../guide/basemaps)); its children draw from them, one set of tiles and workers for all:

- `<Geometry>`: the fills, lines and buildings as geometry (`vectors()`; `extraLayers` adds style layers, a
  `fill-extrusion` raising buildings the style draws flat);
- `<Trees>`, `<Lamps>`, `<Furniture>`: the trees of its woods and parks, the street lamps, the street furniture;
- `<Raster>`: its fills, lines and circles drawn into images over the ground (`raster()`), the light way over the relief;
- `<Labels>`: its labels, hidden by the buildings of a `<Geometry>` beside them.

```tsx
<VectorTiles style={OPENFREEMAP_STYLES.liberty}>
  <Geometry roofs="generated" />
  <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
  <Lamps />
  <Labels />
</VectorTiles>
```

Each takes the options of its method as props, compared by value: an object written inline (`colors`) keeps the
layer; functions and layers by identity, so keep them at the module's level or in a memo. Another value makes the layer
anew, the tiles kept; another `style` makes the tiles anew. `useVectorTiles()` gives the tiles to a component of your
own under it, for what has no component. The refs and `onLayer` give the layers, `onTiles`
the tiles.

`<Geometry>` stands among the layers of the components (`order`). `paint` is compared by value and only what changed
is sent (`setPaintProperty`, the tiles not cut again), by style layer id or as a function of each style layer drawn;
`facades` shows the walls' windows and `drape` lays a raster on the roofs, without cutting the tiles again (keep the
same `drape` object from one render to the next); `visible` shows or hides it. The ref gives its
`VectorLayer`, for `map.pickFeature`:

```tsx
const WATER = (l: StyleLayer) => l['source-layer'] === 'water' || l['source-layer'] === 'waterway';
const BLUE = (l: StyleLayer) => ({ [l.type === 'fill' ? 'fill-color' : 'line-color']: '#2f7fc4' });

const water = useRef<VectorLayer>(undefined);
<VectorTiles>
  <Geometry ref={water} layers={WATER} paint={BLUE} visible={shown} />
</VectorTiles>
```

`<VectorGeometry style>` is a `<Geometry>` with tiles of its own, when it is the only part drawn from them.

## Flows

A flow layer takes its fields as any other layer takes its data; a new `time` mixes the model's hours there, the
particles going on (`setTime`). The file is read by the map's workers once the map is there (`windGrids`, see
[loading data](./loading)):

```tsx
const Wind = ({ time }: { time: number }) => {
  const fields = useSource(windGrids('gfs-wind-10m.grib2'));

  return fields ? <Layer type="flow" fields={fields} time={time} /> : null;
};
```

The wind through a city's streets is a layer of the map on a basemap's style: a `<StreetWind styleUrl={…}>` (or
`<Layer type="streetWind">`), `wind` the
wind above the town (`[u, v]` m/s, `windAt` of the model's fields), the flow turned to it as it changes (the example
[Wind in the streets](../examples/wind-streets)).

## Custom layers

`<CustomLayer>` draws your WebGPU code or a three.js scene in the map's frame, tested against its depth (see
[custom layers](../layers/custom)), among the layers of the components (`order`); another `layer` object makes it
anew, so keep it in a memo:

```tsx
const scene = useMemo(() => threeLayer(), []);
<CustomLayer layer={scene} order={1} />
```
