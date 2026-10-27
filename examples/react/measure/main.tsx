/**
 * Measure in React: lengths, areas and heights in space on the roofs of Bâtiments 3D and the IGN relief, around the
 * Tour Montparnasse. The mode and the points are states, the map's clicks adding to them (`map.pickSurface` through
 * the ref); what is measured is a `<Layer type="lines" altitudeReference="ground">` in space, declared after the
 * buildings so that they hide it; its labels are drawn over the map in SVG at each frame (`useMapEvent('render')`,
 * without a render of React), and the panel gives the figures (`shared/measure.ts`, as the TypeScript example).
 */
import { batiments3d, type GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { Geometry, IsardMap, Labels, Layer, useMap, useMapEvent, VectorTiles } from 'isard/react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { drawLabels, figuresText, type MeasuredPoint, type MeasureMode, pathOf } from '../../shared/measure.ts';
import { element } from '../../shared/page.ts';

const BUILDINGS_3D = batiments3d({ color: '#ddd8cc' });
const IGN_RELIEF = { model: 'ign' } as const;

/** What each mode asks for */
const HELP: Record<MeasureMode, string> = {
  distance:
    'Click points on the roofs, the walls or the ground: each segment gives its length in space, and how much it climbs.',
  area: 'Click the corners of a roof, a square or a courtyard: its area on the ground, and in space (a sloping roof).',
  height: 'Click a point: its height above the ground under it. The top of the Tour Montparnasse, a chimney, a tree.',
};

/** The labels of what is measured over the map, drawn again at each frame */
const Labels3d = ({ points, mode }: { points: MeasuredPoint[]; mode: MeasureMode }) => {
  const map = useMap();
  const overlay = useRef<SVGSVGElement>(null);
  const draw = useCallback(() => {
    if (map && overlay.current) {
      drawLabels(overlay.current, points, (lonLat, height) => map.project(lonLat, height), mode);
    }
  }, [map, points, mode]);

  // Draws the labels when the points change (a frame may not come: the camera still); nothing to undo
  useEffect(draw, [draw]);
  useMapEvent('render', draw);

  return (
    <svg id="overlay" ref={overlay}>
      <title>Measured line</title>
    </svg>
  );
};

const App = () => {
  const map = useRef<GeoMap>(undefined);
  const [points, setPoints] = useState<MeasuredPoint[]>([]);
  const [mode, setMode] = useState<MeasureMode>('distance');
  const path = useMemo(() => pathOf(points, mode), [points, mode]);
  // Another mode: its points start again
  const choose = (next: MeasureMode) => {
    setMode(next);
    setPoints([]);
  };

  return (
    <>
      <IsardMap
        ref={map}
        id="map"
        center={[2.3219, 48.8421]}
        zoom={16}
        pitch={55}
        bearing={30}
        basemap="none"
        terrain={IGN_RELIEF}
        onClick={({ point }) => {
          const hit = map.current?.pickSurface(point);

          if (!hit) return;
          setPoints((before) => [
            ...before,
            { ...hit, altitude: (map.current?.elevationAt(hit.lonLat) ?? 0) + hit.height },
          ]);
        }}
      >
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry buildings3d={BUILDINGS_3D} />
          <Labels />
        </VectorTiles>
        {/* After the buildings: those in front of the line hide it */}
        <Layer type="lines" data={path} color="#ffcc33" width={4} altitudeReference="ground" />
        <Labels3d points={points} mode={mode} />
      </IsardMap>
      <div className="panel">
        <h1>Measure</h1>
        <p className="modes">
          {(['distance', 'area', 'height'] as const).map((m) => (
            <button key={m} type="button" className={m === mode ? 'on' : ''} onClick={() => choose(m)}>
              {m[0]?.toUpperCase()}
              {m.slice(1)}
            </button>
          ))}
        </p>
        <p>{HELP[mode]}</p>
        <p>
          <output>{figuresText(points, mode)}</output>
        </p>
        <p className="buttons">
          <button type="button" onClick={() => setPoints((before) => before.slice(0, -1))}>
            Undo
          </button>{' '}
          <button type="button" onClick={() => setPoints([])}>
            Clear
          </button>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
