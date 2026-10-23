/**
 * Paris by night in React: the 3D vector map of OpenFreeMap's Liberty style (`<VectorGeometry>`, the trees and the
 * labels in a small component) once the sun has set (`sun` with a date of the night): lit windows, glowing streets. A
 * clock (the examples' own, in a small component) goes through the day.
 */
import { OPENFREEMAP_STYLES } from 'isard';
import { IsardMap, useMap, VectorGeometry } from 'isard/react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { clock } from '../../shared/clock.ts';
import { element } from '../../shared/page.ts';

/** The trees of the style's parks and woods, and its labels, once the map is there; freed when unmounted */
const TreesAndLabels = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    tiles.labels();

    return () => {
      tiles.destroy();
    };
  }, [map]);

  return null;
};

/** The clock the hour is set by (the examples' own, shared with the TypeScript version), `hour` its state */
const Clock = ({ hour, onChange }: { hour: number; onChange: (hour: number) => void }) => {
  const parent = useRef<HTMLDivElement>(null);
  const latest = useRef({ hour, onChange });
  const made = useRef<ReturnType<typeof clock>>(undefined);

  latest.current = { hour, onChange };
  useEffect(() => {
    if (!parent.current) return;

    const c = clock(parent.current, {
      hour: latest.current.hour,
      label: '21 June',
      onChange: (h) => latest.current.onChange(h),
    });

    made.current = c;

    return () => {
      c.destroy();
    };
  }, []);
  // An hour set from outside: the hands moved
  useEffect(() => {
    made.current?.set(hour);
  }, [hour]);

  return <div ref={parent} />;
};

const App = () => {
  // 23:30 by default
  const [hour, setHour] = useState(23.5);
  // The 21st of June in Paris (UTC + 2) at that hour: the sun where it stands then, the night after it sets
  const sun = useMemo(() => ({ date: new Date(Date.UTC(2026, 5, 21, 0, Math.round((hour - 2) * 60))) }), [hour]);

  return (
    <>
      <IsardMap id="map" center={[2.3322, 48.8705]} zoom={16.4} pitch={70} bearing={-20} basemap="none" sun={sun}>
        <VectorGeometry style={OPENFREEMAP_STYLES.liberty} />
        <TreesAndLabels />
      </IsardMap>
      <div className="panel">
        <h1>Paris by night</h1>
        <p>
          The 3D vector map once the sun has set: the windows of the buildings lit floor by floor, the streets glowing,
          the labels over them. Turn and tilt the map; turn the clock's hour hand, or let the day run.
        </p>
        <Clock hour={hour} onChange={setHour} />
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
