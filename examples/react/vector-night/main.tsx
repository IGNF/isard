/**
 * Paris by night in React: the 3D vector map of OpenFreeMap's Liberty style (`<VectorTiles>`: its geometry, trees,
 * street lamps, furniture and labels) once the sun has set (`sun` with a date of the night): lit windows, glowing streets. A
 * clock (the examples' own, `shared/Clock.tsx`) goes through the day.
 */
import { OPENFREEMAP_STYLES } from 'isard';
import { Furniture, Geometry, IsardMap, Labels, Lamps, Trees, VectorTiles } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

const App = () => {
  // 23:30 by default
  const [hour, setHour] = useState(23.5);
  // The 21st of June in Paris (UTC + 2) at that hour: the sun where it stands then, the night after it sets
  const sun = useMemo(() => ({ date: new Date(Date.UTC(2026, 5, 21, 0, Math.round((hour - 2) * 60))) }), [hour]);

  return (
    <>
      <IsardMap id="map" center={[2.3322, 48.8705]} zoom={16.4} pitch={70} bearing={-20} basemap="none" sun={sun}>
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry />
          <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
          <Lamps />
          <Furniture />
          <Labels />
        </VectorTiles>
      </IsardMap>
      <div className="panel">
        <h1>Paris by night</h1>
        <p>
          The 3D vector map once the sun has set: the windows of the buildings lit floor by floor, the streets glowing,
          the labels over them. Turn and tilt the map; turn the clock's hour hand, or let the day run.
        </p>
        <Clock hour={hour} label="21 June" onChange={setHour} />
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
