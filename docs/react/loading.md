# Loading data

What a page loads (a GeoJSON file, the Géoplateforme's features, a model, a model's grids, an IFC file, panoramas) is
declared, not written as an effect: `isard/react` loads it when the component mounts, again only when what is loaded
changes, gives it up when the component goes (its fetch aborted), and lets go of what it made (a layer removed, a file
closed). React's strict mode, which mounts twice in development, loads once what it keeps. No `useEffect`, no
`AbortController`, no flag to check after an `await`.

## Sources

`useSource` gives what a source loads once it is there, `undefined` before: give it to a `<Layer>` as its data.

```tsx
import { IsardMap, Layer, useSource, wfs } from 'isard/react';

type Building = { hauteur: number | null };

const City = () => {
  const buildings = useSource(wfs<Building>('BDTOPO_V3:batiment', [2.414, 48.84, 2.432, 48.851]));

  return (
    <IsardMap center={[2.4225, 48.8452]} zoom={16} pitch={60} style={{ height: 480 }}>
      <Layer type="extrusions" data={buildings} height={(p) => p.hauteur ?? 6} />
    </IsardMap>
  );
};
```

| Source | What it loads |
|---|---|
| `geojson(url)` | a GeoJSON file |
| `gpx(url)` | a GPX file's tracks, routes and waypoints (`parseGpx`) |
| `shapefile(url)` | a Shapefile, zipped or its `.shp` with the parts beside it, reprojected from its `.prj` (`loadShapefile`) |
| `wfs(typeName, box, { count, srsName })` | the Géoplateforme's features of a type in a box (`geoplateformeWfs`) |
| `ogcFeatures(url, collection, { bbox, filter, … })` | the features of a collection of an OGC API - Features service, by box or CQL2 filter (`ogcFeatures`) |
| `collada(url)` | a COLLADA model read into a glTF binary: a models layer's `data` |
| `windGrids(url, { u, v, level })` | the wind of a GRIB2 or NetCDF file (`map.readGrids`, `windFields`): a flow layer's `fields`, read by the map's workers (inside an `<IsardMap>`, or `useSource(source, { map })` with the map its `onLoad` gave) |
| `source(key, load)` | your own: `load(signal)` gives a promise, `key` tells sources apart (`source('bdtopo', () => bdtopoBuildings(box))`) |

A source is plain data compared by its key: written inline, at every render, it loads nothing again; another URL or
box loads anew. `useSource(source, { onError })` is told of a failure (logged by default).

`useLoaded(key, load, { onError, dispose })` loads anything else the same way: `key` a string, or an object compared by
identity (undefined: nothing loaded yet), `dispose` given what was loaded when the key changes or the component goes.

```tsx
const terrain = useLoaded('terrain', loadTerrain);
```

## IFC models

`<Ifc>` reads an IFC file in a worker (`loadIfc`), shows its storeys as they are meshed, from the lowest up, and closes
the file when it goes. It stands where its file places it (`model.place`) unless `instance` says where; `hidden` keeps
its layers without instances, `upTo` shows the storeys up to one.

```tsx
<IsardMap center={[8.43668, 49.10044]} zoom={20} pitch={55}>
  <Ifc
    url="AC20-FZK-Haus.ifc"
    altitudeReference="ground"
    onLoad={(model) => setModel(model)}
    onLayer={(layer, storey, model) => layers.set(layer, model)}
  />
</IsardMap>
```

Live: [IFC models](../examples/ifc), [a georeferenced BIM scene](../examples/ifc-scene), [a section box](../examples/section-box).

## Street level

`<Panoramas {...options} enter={start} onLoad={setPanoramas} />` (`start`: `{ index: 0 }`) adds panoramas (`map.addPanoramas`), walks in
from the start if `enter` says where, and removes them when it goes. `<Photo {...panoramaxPhoto(picture)} />` stands a
photo where it was taken (`map.addPhoto`), on its side of the line in a `<Swipe>`. `<FirstPerson lonLat bearing />` puts
the eye at street level while mounted.

Live: [Panoramas](../examples/panoramas), [Panoramax](../examples/panoramax), [Panoramax 360°](../examples/panoramax-360).

## Each frame

`useFrame((time) => …)` runs at each of the browser's frames while mounted: a turning globe, a scene of your own.
`useMapRedraw(draw)` draws an overlay of your own after each frame of the map, and at once whenever `draw` changes (from
a `useCallback` of what it shows: the camera may be still); `useMapRedraw(resample, 'idle')` runs once what is in view
has loaded.

```tsx
useFrame(() => map?.requestRender());
useMapRedraw(useCallback(() => drawLabels(svg, points), [points]));
```

Live: [the globe](../examples/globe), [three.js](../examples/threejs), [measure](../examples/measure).
