/**
 * Vector basemaps in React: OpenFreeMap's styles drawn from its vector tiles (OpenStreetMap data, the OpenMapTiles
 * schema), and a subset of a style on its own raster layer, restyled: the rivers and water areas in a strong blue, over
 * the basemap (they could go over a flood layer of the application). Or the style's own water layers drawn as geometry
 * (`<VectorGeometry>`): sharp at any zoom, recolored without cutting the tiles again, a river picked by a click.
 */
import type { LonLat, StyleLayer, VectorLayer, VectorSublayer } from 'isard';
import { IsardMap, Popup, Raster, useMap, useMapEvent, VectorGeometry, VectorTiles } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const STYLES = ['positron', 'liberty', 'bright'] as const;
type Style = (typeof STYLES)[number];

/** The style layers of the water, drawn as geometry (at the module's level: another function would make it anew) */
const WATER = (layer: StyleLayer) => ['water', 'waterway'].includes(layer['source-layer'] ?? '');
/** Their color, by kind */
const BLUE = (layer: VectorSublayer) => ({ [layer.kind === 'fill' ? 'fill-color' : 'line-color']: '#2f7fc4' });

/** The water areas and the rivers, in the style's source and its source layers */
const RIVERS: StyleLayer[] = [
  {
    id: 'water',
    type: 'fill',
    'source-layer': 'water',
    paint: { 'fill-color': '#2f7fc4', 'fill-opacity': 0.55 },
  },
  {
    id: 'rivers',
    type: 'line',
    'source-layer': 'waterway',
    layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: {
      'line-color': '#2f7fc4',
      'line-width': {
        stops: [
          [10, 1],
          [16, 5],
        ],
      },
    },
  },
];
/** None of the style's own layers: only the rivers */
const NONE = () => false;

/** The rivers of the basemap's data on a raster layer of their own, drawn from vector tiles of their own while shown */
const Rivers = ({ shown }: { shown: boolean }) =>
  shown ? (
    <VectorTiles>
      <Raster layers={NONE} extraLayers={RIVERS} />
    </VectorTiles>
  ) : null;

/** The style's own water layers drawn as geometry, recolored; a river or a lake picked: its name */
const Water = ({ shown }: { shown: boolean }) => {
  const map = useMap();
  const water = useRef<VectorLayer>(undefined);
  const [told, setTold] = useState<{ lonLat: LonLat; name: string }>();

  useMapEvent('click', async ({ point, lonLat }) => {
    const name =
      water.current && (await map?.pickFeature(point, { layers: [water.current] }))?.feature?.properties?.name;

    setTold(lonLat && typeof name === 'string' ? { lonLat, name } : undefined);
  });

  return (
    <>
      <VectorGeometry ref={water} layers={WATER} paint={BLUE} visible={shown} />
      {told && (
        <Popup lonLat={told.lonLat} onClose={() => setTold(undefined)}>
          {told.name}
        </Popup>
      )}
    </>
  );
};

const App = () => {
  const [style, setStyle] = useState<Style>('positron');
  const [rivers, setRivers] = useState(true);
  // Opened at `#geometry`: the rivers as geometry from the start
  const [geometry, setGeometry] = useState(() => location.hash === '#geometry');

  return (
    <>
      <IsardMap id="map" center={[1.909, 47.902]} zoom={13} basemap={`osm-${style}`} projection="mercator">
        <Rivers shown={rivers && !geometry} />
        <Water shown={rivers && geometry} />
      </IsardMap>
      <div className="panel">
        <h1>Vector basemaps</h1>
        <p>
          OpenFreeMap's styles drawn from its vector tiles (OpenStreetMap data), and a subset of a style on its own
          layer: the rivers, restyled. As geometry, they stay sharp at any zoom; click one for its name.
        </p>
        <p>
          {STYLES.map((id) => (
            <button key={id} type="button" className={id === style ? 'on' : ''} onClick={() => setStyle(id)}>
              {id}
            </button>
          ))}{' '}
          <label>
            <input type="checkbox" checked={rivers} onChange={(e) => setRivers(e.target.checked)} /> rivers
          </label>{' '}
          <label>
            <input type="checkbox" checked={geometry} onChange={(e) => setGeometry(e.target.checked)} /> as geometry
          </label>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
