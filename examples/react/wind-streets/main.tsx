/**
 * Wind in the streets in React: the wind through the streets of Paris around the Louvre, as particles at street level
 * between the buildings of OpenFreeMap's Liberty style (`streetWind` on the tiles of the `<VectorTiles>` around:
 * `useVectorTiles`), the wind far away NOAA's GFS model's at the map's center (`windAt` over its GRIB2 file) at the clock's
 * hour, a state the streets' wind follows (`setWind`).
 */
import { type FlowLayer, OPENFREEMAP_STYLES, type TimedField, windAt, windFields } from 'isard';
import { Geometry, IsardMap, Labels, useMap, useVectorTiles, VectorTiles } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

/** The model's run: 22 October 2026 at 00:00 UTC, its 10 m wind every 6 hours */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
const POINTS = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

/** The streets' wind, once the tiles around are there; the model's wind at the center at `hour` */
const Streets = ({ hour, onWind }: { hour: number; onWind: (text: string) => void }) => {
  const map = useMap();
  const tiles = useVectorTiles();
  const streets = useRef<FlowLayer & { setWind(wind: [number, number]): void }>(undefined);
  const [fields, setFields] = useState<TimedField[]>();

  useEffect(() => {
    if (!map || !tiles) return;

    const flow = tiles.streetWind({
      colors: [
        [0, '#1d4e89'],
        [2, '#2a9d8f'],
        [4, '#e9c46a'],
        [7, '#e76f51'],
        [10, '#9b2226'],
      ],
      width: 2.5,
      density: 90,
      speed: 120,
    });

    streets.current = flow;
    map.readGrids('../../wind/gfs-wind-10m.grib2').then((grids) => setFields(windFields(grids)));

    return () => {
      if (map.hasLayer(flow)) flow.remove();
    };
  }, [map, tiles]);
  // The model's wind at the center at the hour, for the streets and in words
  useEffect(() => {
    if (!map || !fields) return;

    const wind = windAt(fields, RUN + hour * HOUR, map.getCamera().center) ?? [0, 0];
    const [u, v] = wind;
    const from = ((Math.atan2(-u, -v) * 180) / Math.PI + 360) % 360;

    streets.current?.setWind(wind);
    onWind(`${Math.hypot(u, v).toFixed(1)} m/s from the ${POINTS[Math.round(from / 45) % 8]}`);
  }, [map, fields, hour, onWind]);

  return null;
};

const App = () => {
  const [hour, setHour] = useState(12);
  const [wind, setWind] = useState('');

  return (
    <>
      <IsardMap id="map" center={[2.3376, 48.8606]} zoom={16.4} pitch={55} bearing={30} basemap="none">
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry />
          <Labels />
          <Streets hour={hour} onWind={setWind} />
        </VectorTiles>
      </IsardMap>
      <div className="panel">
        <h1>Wind in the streets</h1>
        <p>
          The wind through the streets around the Louvre, round the buildings and faster through the narrow streets,
          from NOAA's GFS model at the hour of the clock: <output>{wind}</output>.
        </p>
        <p className="note">
          The particles show the wind of the hour on the clock, as smoke shows the air in a wind tunnel: they follow it,
          sped up to be seen. The clock alone moves time on.
        </p>
        <Clock hour={hour} label="22 October (UTC)" onChange={setHour} />
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
