/**
 * Wind in the streets in React: the wind through the streets of Paris around the Louvre, as particles at street level
 * between the buildings of OpenFreeMap's Liberty style (a `<StreetWind>` on that style), the wind far away
 * NOAA's GFS model's at the map's center (`windAt` over its GRIB2 file, read by the map's workers: `useSource` of
 * `windGrids`, given the map its `onLoad` gave) at the clock's hour, the streets' flow turned to it (its `wind` prop).
 */
import { type GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { Geometry, IsardMap, Labels, StreetWind, useSource, VectorTiles, windGrids } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

/** The model's run: 22 October 2026 at 00:00 UTC, its 10 m wind every 6 hours */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
const POINTS = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

/** The center of the view, where the model's wind is read */
const CENTER: [number, number] = [2.3376, 48.8606];
/** The street flow's look */
const COLORS: [number, string][] = [
  [0, '#1d4e89'],
  [2, '#2a9d8f'],
  [4, '#e9c46a'],
  [7, '#e76f51'],
  [10, '#9b2226'],
];

/** A wind in words: its speed and where it comes from */
const words = ([u, v]: [number, number]) => {
  const from = ((Math.atan2(-u, -v) * 180) / Math.PI + 360) % 360;

  return `${Math.hypot(u, v).toFixed(1)} m/s from the ${POINTS[Math.round(from / 45) % 8]}`;
};

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [hour, setHour] = useState(12);
  // The model's file read by the map's workers once the map is there
  const fields = useSource(windGrids('../../wind/gfs-wind-10m.grib2'), { map });
  // Its wind at the center at the hour: the streets' flow turned to it
  const wind = fields && map && (map.windAt(fields, RUN + hour * HOUR, CENTER) ?? [0, 0]);

  return (
    <>
      <IsardMap id="map" center={CENTER} zoom={16.4} pitch={55} bearing={30} basemap="none" onLoad={setMap}>
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry />
          <Labels />
        </VectorTiles>
        {wind && (
          <StreetWind
            styleUrl={OPENFREEMAP_STYLES.liberty}
            colors={COLORS}
            width={2.5}
            density={90}
            speed={120}
            wind={wind}
          />
        )}
      </IsardMap>
      <div className="panel">
        <h1>Wind in the streets</h1>
        <p>
          The wind through the streets around the Louvre, round the buildings and faster through the narrow streets,
          from NOAA's GFS model at the hour of the clock: <output>{wind ? words(wind) : ''}</output>.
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
