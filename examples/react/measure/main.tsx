/**
 * Measure in React: lengths in space between points clicked on the roofs of Bâtiments 3D and the IGN relief, around
 * the Tour Montparnasse. The points are a state the map's clicks add to (`map.pickSurface` through the ref); the line
 * is a `<Layer type="lines" altitudeReference="ground">` in space, declared after the buildings so that they hide it;
 * its labels are drawn over the map in SVG at each frame (`useMapEvent('render')`, without a render of React), and the
 * panel gives the figures (`shared/measure.ts`, as the TypeScript example).
 */
import { batiments3d, type GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { Geometry, IsardMap, Labels, Layer, useMap, useMapEvent, VectorTiles } from 'isard/react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { drawLabels, figuresText, type MeasuredPoint, pathOf } from '../../shared/measure.ts';
import { element } from '../../shared/page.ts';

const BUILDINGS_3D = batiments3d({ color: '#ddd8cc' });
const IGN_RELIEF = { model: 'ign' } as const;

/** The labels of the line over the map, drawn again at each frame */
const Labels3d = ({ points }: { points: MeasuredPoint[] }) => {
  const map = useMap();
  const overlay = useRef<SVGSVGElement>(null);
  const draw = useCallback(() => {
    if (map && overlay.current) drawLabels(overlay.current, points, (lonLat, height) => map.project(lonLat, height));
  }, [map, points]);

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
  const path = useMemo(() => pathOf(points), [points]);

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
        <Labels3d points={points} />
      </IsardMap>
      <div className="panel">
        <h1>Measure</h1>
        <p>
          Click points on the roofs, the walls or the ground: each segment gives its length in space, and how much it
          climbs. Click the foot of the Tour Montparnasse, then its top, for its height. A right drag turns around the
          point grabbed, a roof as the ground.
        </p>
        <p>
          <output>{figuresText(points)}</output>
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
