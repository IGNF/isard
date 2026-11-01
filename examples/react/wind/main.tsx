import { IsardMap, Layer, useSource, windGrids } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

/** The model's run: 22 October 2026 at 00:00 UTC */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;

/** The wind of the model's file, read once the map is there, as a flow layer at `time` */
const Wind = ({ time, playing }: { time: number; playing: boolean }) => {
  const fields = useSource(windGrids('../../wind/gfs-wind-10m.grib2'));

  return fields ? <Layer type="flow" fields={fields} time={time} playing={playing} /> : null;
};

const App = () => {
  const [hour, setHour] = useState(6);
  const [playing, setPlaying] = useState(true);
  const time = useMemo(() => RUN + hour * HOUR, [hour]);

  return (
    <>
      <IsardMap id="map" center={[-30, 45]} zoom={2.4} basemap="osm-dark">
        <Wind time={time} playing={playing} />
      </IsardMap>
      <div className="panel">
        <h1>Wind</h1>
        <p>
          The wind 10 m above the ground over the whole world through a day, as particles it carries, colored by its
          speed: NOAA's GFS model, its run of 22 October 2026 at 00:00 UTC every 6 hours, read from its GRIB2 file. Turn
          the clock's hour hand, or let the day run; zoom in on a storm.
        </p>
        <p className="note">
          The particles show the wind of the hour on the clock, as smoke shows the air in a wind tunnel: they follow its
          directions, sped up to be seen. The clock alone moves time on.
        </p>
        <p>
          <button type="button" onClick={() => setPlaying((p) => !p)}>
            {playing ? '❚❚ Pause the wind' : '▶ Play the wind'}
          </button>
        </p>
        <Clock hour={hour} label="22 October (UTC)" onChange={setHour} />
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
