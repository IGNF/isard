/**
 * Elevation profile in React: the relief along a line, from Chamonix up to the Aiguille du Midi. The line's ends are
 * a state the two draggable `<Marker>`s set; the line (`<Layer type="lines">`) and the dot under the chart's cursor
 * (`<Layer type="circles">`) follow it; the profile is sampled again (`map.altitudeAboveSea`) when an end is dropped and
 * when finer relief has loaded (`useMapEvent('idle')`), and drawn as an SVG chart (`shared/profile.ts`).
 */
import type { FeatureCollection, LonLat } from 'isard';
import { IsardMap, Layer, useMap, useMapRedraw } from 'isard/react';
import { Marker } from 'isard/ui/react';
import { type PointerEvent, useCallback, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import {
  CHART,
  chart,
  END,
  lengthText,
  type ProfilePoint,
  pointAt,
  START,
  sample,
  summary,
} from '../../shared/profile.ts';

const lineOf = ([a, b]: [LonLat, LonLat]): FeatureCollection => ({
  type: 'FeatureCollection',
  features: [{ type: 'Feature', properties: {}, geometry: { type: 'LineString', coordinates: [a, b] } }],
});
const pointOf = (at?: LonLat): FeatureCollection => ({
  type: 'FeatureCollection',
  features: at ? [{ type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: at } }] : [],
});

/** The line, its ends' pins and the dot; the profile sampled for `onProfile` once the ends are set or finer relief
 * has loaded */
const Line = ({
  ends,
  dragging,
  at,
  onEnds,
  onDrop,
  onProfile,
}: {
  ends: [LonLat, LonLat];
  dragging: [LonLat, LonLat];
  at: LonLat | undefined;
  onEnds: (ends: [LonLat, LonLat]) => void;
  onDrop: (ends: [LonLat, LonLat]) => void;
  onProfile: (points: ProfilePoint[]) => void;
}) => {
  const map = useMap();
  const resample = useCallback(() => {
    if (map) onProfile(sample(ends[0], ends[1], (p) => map.altitudeAboveSea(p)));
  }, [map, ends, onProfile]);
  const line = useMemo(() => lineOf(dragging), [dragging]);
  const dot = useMemo(() => pointOf(at), [at]);
  const moved = (i: number, lonLat: LonLat): [LonLat, LonLat] => (i ? [dragging[0], lonLat] : [lonLat, dragging[1]]);

  // Sampled when the ends change, and again once finer relief has loaded
  useMapRedraw(resample, 'idle');

  return (
    <>
      <Layer type="lines" data={line} color="#ffcc33" width={4} />
      <Layer type="circles" data={dot} color="#ffcc33" radius={7} strokeColor="#1d2433" strokeWidth={2} />
      {dragging.map((lonLat, i) => (
        <Marker
          // biome-ignore lint/suspicious/noArrayIndexKey: the two ends, always in this order
          key={i}
          lonLat={lonLat}
          draggable
          onDrag={(p) => onEnds(moved(i, p))}
          onDragEnd={(p) => onDrop(moved(i, p))}
        />
      ))}
    </>
  );
};

const App = () => {
  const [ends, setEnds] = useState<[LonLat, LonLat]>([START, END]);
  const [dragging, setDragging] = useState<[LonLat, LonLat]>([START, END]);
  const [points, setPoints] = useState<ProfilePoint[]>([]);
  const [hovered, setHovered] = useState<ProfilePoint>();
  const drawn = useMemo(() => chart(points), [points]);
  const { length, lowest, highest, climb, descent } = summary(points);
  const drop = useCallback((next: [LonLat, LonLat]) => {
    setDragging(next);
    setEnds(next);
  }, []);
  const hover = (event: PointerEvent<SVGSVGElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const x = ((event.clientX - box.left) / box.width) * CHART.width;

    setHovered(pointAt(points, (x - CHART.margin) / (CHART.width - 2 * CHART.margin)));
  };

  return (
    <>
      <IsardMap id="map" preset="ign-ortho-3d" center={[6.88, 45.899]} zoom={12.9} pitch={58} bearing={-160}>
        <Line
          ends={ends}
          dragging={dragging}
          at={hovered?.lonLat}
          onEnds={setDragging}
          onDrop={drop}
          onProfile={setPoints}
        />
      </IsardMap>
      <div className="panel">
        <h1>Elevation profile</h1>
        <p>
          The relief along a line, from Chamonix up to the Aiguille du Midi. Drag the pins; move over the chart to see
          the point on the map.
        </p>
        <svg
          className="profile"
          viewBox={`0 0 ${CHART.width} ${CHART.height}`}
          preserveAspectRatio="none"
          onPointerMove={hover}
          onPointerLeave={() => setHovered(undefined)}
        >
          <title>Elevation profile</title>
          <path className="area" d={drawn.area} />
          <path className="line" d={drawn.line} />
          {hovered && <circle r="3.5" cx={drawn.x(hovered.distance)} cy={drawn.y(hovered.elevation)} />}
        </svg>
        <p>
          <output>
            {points.length
              ? `${lengthText(length)} · ${Math.round(lowest)} to ${Math.round(highest)} m · ↗ ${Math.round(climb)} m · ↘ ${Math.round(descent)} m`
              : 'Waiting for the relief…'}
          </output>
        </p>
        <p>
          <output>{hovered ? `${lengthText(hovered.distance)} along: ${Math.round(hovered.elevation)} m` : ''}</output>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
