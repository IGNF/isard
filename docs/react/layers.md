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
| `data` | `setData`: the features sent again, the layer kept |
| `values` (a `Float32Array`, one per feature or node) | `setValues`: the layer colored by its `ramp` |
| `filter` | `setFilter`: the features shown, nothing else sent again |
| its style (`color`, `width`, `opacity`, `visible`…) | `setStyle`, the changed keys only |
| `instances` of models, `uniforms` and `textures` of a ground shader, `costs` and `edgeWidths` of a network, `field`, `fields`, `time` and `playing` of a flow | their own setters |
| what is set at creation (`url`, `grid`, `geoid`, `nodes`, `code`…), a key taken away, the `type` | the layer made anew, in its place |

Props are compared by identity: data, arrays and functions made anew at each render are sent again at each render.
Keep them in a state or a memo:

```tsx
const data = useMemo(() => toGeoJson(rows), [rows]);
const color = useCallback((p: Station) => (p.open ? '#2a9d8f' : '#999'), []);
<Layer type="circles" data={data} color={color} />
```

## Order

The layers of the components are drawn in the order they mounted, the first one at the bottom (under the labels of a
vector basemap). `order` places them otherwise, from the bottom up, whenever they mount:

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

## The handle

The ref, or `onLayer`, gives the layer's handle, typed by its `type`, for what is not a prop (`setValues` of a network, `featureAt` of 3D
Tiles, `ready`); a layer made anew gives its new handle:

Live: [Travel times on hover](../examples/network).

```tsx
const network = useRef<NetworkLayer>(undefined);
<Layer ref={network} type="network" nodes={nodes} edges={edges} />
useMapEvent('hover', (e) => network.current?.setValues(times(e.lonLat)));
```

## Vector tiles as geometry

`<VectorGeometry>` draws the fills and lines of a MapLibre style as geometry (`vectorTiles().vectors()`, see
[Basemaps and relief](../guide/basemaps)), among the layers of the components (`order`). Another `style` or `layers`
function makes it anew, so keep them at the module's level or in a memo; `paint` is compared by value and only what
changed is sent (`setPaintProperty`, the tiles not cut again), by style layer id or as a function of each style layer
drawn; `roofs` makes it anew too, `facades` shows the walls' windows without cutting the tiles again; `visible`
shows or hides it. The ref gives its `VectorLayer`, for `map.pickFeature`:

```tsx
const WATER = (l: StyleLayer) => l['source-layer'] === 'water' || l['source-layer'] === 'waterway';
const BLUE = (l: VectorSublayer) => ({ [l.kind === 'fill' ? 'fill-color' : 'line-color']: '#2f7fc4' });

const water = useRef<VectorLayer>(undefined);
<VectorGeometry ref={water} layers={WATER} paint={BLUE} visible={shown} />
```

## Flows

A flow layer takes its fields as any other layer takes its data; a new `time` mixes the model's hours there, the
particles going on (`setTime`). The file is read once the map is there (`useMap`):

```tsx
const Wind = ({ time }: { time: number }) => {
  const map = useMap();
  const [fields, setFields] = useState<TimedField[]>();

  useEffect(() => {
    map?.readGrids('gfs-wind-10m.grib2').then((grids) => setFields(windFields(grids)));
  }, [map]);

  return fields ? <Layer type="flow" fields={fields} time={time} /> : null;
};
```

The wind through a city's streets belongs to its vector tiles: `useMap()` then `map.vectorTiles({ style }).streetWind()`
in an effect, `tiles.destroy()` on its way out (the example [Wind in the streets](../examples/wind-streets)).

## Custom layers

`<CustomLayer>` draws your WebGL code or a three.js scene in the map's frame and depth (see
[custom layers](../layers/custom)), among the layers of the components (`order`); another `layer` object makes it
anew, so keep it in a memo:

```tsx
const scene = useMemo(() => threeLayer(), []);
<CustomLayer layer={scene} order={1} />
```
