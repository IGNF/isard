/**
 * Rising water in React: the Seine rising through Paris over the IGN's terrain model, a ground layer
 * (`<Layer type="ground">`) whose level is a state the slider and the buttons set (only its uniform sent again), the
 * BD TOPO buildings standing in the water (a `fill-extrusion` layer of PLAN IGN's vector tiles, `<Geometry extraLayers>`). The flooded area and the depth under the cursor come from the same grid (`shared/flood.ts`).
 */
import { PLAN_STYLES, type StyleLayer } from 'isard';
import { Geometry, IsardMap, Layer, useLoaded, useMapEvent, VectorTiles } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  depthAt,
  depthText,
  floodedArea,
  LEVELS,
  loadTerrain,
  SCALE_ZERO,
  type Terrain,
  waterLayer,
} from '../../shared/flood.ts';
import { element } from '../../shared/page.ts';

/** PLAN IGN's buildings (bati_surf, which the style draws flat) at their height (BD TOPO's `hauteur`), their
 * surfaces without one (cemeteries, sports grounds) and the style's own layers left out */
const BUILDINGS: StyleLayer[] = [
  {
    id: 'buildings',
    type: 'fill-extrusion',
    'source-layer': 'bati_surf',
    filter: ['>', ['coalesce', ['get', 'hauteur'], 0], 0],
    paint: { 'fill-extrusion-color': '#e4e1d8', 'fill-extrusion-height': ['get', 'hauteur'] },
  },
];
const NONE = () => false;

/** The water at `level` (metres above sea level), and the depth under the cursor told to `onDepth` */
const Water = ({ terrain, level, onDepth }: { terrain: Terrain; level: number; onDepth: (text: string) => void }) => {
  // The grid uploaded once: only the level changes
  const base = useMemo(() => waterLayer(terrain, SCALE_ZERO), [terrain]);
  const uniforms = useMemo(() => ({ ...base.uniforms, level: level }), [base, level]);

  useMapEvent('hover', ({ lonLat }) => {
    const depth = lonLat && depthAt(terrain, lonLat, level);

    onDepth(depthText(depth));
  });

  return <Layer type="ground" {...base} uniforms={uniforms} />;
};

/** The IGN's relief, made once: the map takes its options again when their object changes */
const TERRAIN = { model: 'ign' } as const;

const App = () => {
  // The river's terrain grid, loaded once
  const terrain = useLoaded('terrain', loadTerrain);
  const [scale, setScale] = useState(6.1);
  const [depth, setDepth] = useState('');
  const level = SCALE_ZERO + scale;
  const area = useMemo(() => (terrain ? floodedArea(terrain, level) : 0), [terrain, level]);

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3467, 48.8545]}
        zoom={15.2}
        pitch={55}
        bearing={-25}
        basemap="ign-plan-grey-vector"
        terrain={TERRAIN}
      >
        <VectorTiles style={PLAN_STYLES.grey}>
          <Geometry layers={NONE} extraLayers={BUILDINGS} />
        </VectorTiles>
        {terrain && <Water terrain={terrain} level={level} onDepth={setDepth} />}
      </IsardMap>
      <div className="panel">
        <h1>Rising water</h1>
        <p>
          The Seine rising through Paris, over the IGN's terrain model: the water where its level stands over the
          ground, deeper in darker blue.
        </p>
        <p>
          <label>
            Austerlitz scale <output>{scale.toFixed(2)} m</output> (<output>{level.toFixed(2)} m</output> above sea
            level)
            <input
              type="range"
              min="0"
              max="10"
              step="0.05"
              value={scale}
              onChange={(e) => setScale(Number(e.target.value))}
            />
          </label>
        </p>
        <p className="buttons">
          {LEVELS.map(({ name, scale: s }) => (
            <button key={name} type="button" onClick={() => setScale(s)}>
              {name}
            </button>
          ))}
        </p>
        <p>
          Under water: <output>{area.toFixed(1)} km²</output>
        </p>
        <p>
          <output>{depth}</output>
        </p>
        <p className="note">
          One flat level over the ground: the river's slope is left out, and low ground behind the banks floods as soon
          as the level passes it.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
