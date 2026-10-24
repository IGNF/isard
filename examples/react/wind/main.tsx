/**
 * Wind in React: the wind 10 m above the ground over the whole world through a day, from the model's own file (NOAA's
 * GFS, its run of 22 October 2026 at 00:00 UTC every 6 hours, in GRIB2) read in a worker (`map.readGrids`, in a small
 * component once the map is there), as particles carried by it (`<Layer type="flow" fields time>`), their trails
 * colored by its speed, on the globe. The clock's hour is a state the layer's `time` follows, as `playing`.
 */
import { type TimedField, windFields } from 'isard';
import { IsardMap, Layer, useMap } from 'isard/react';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

/** The model's run: 22 October 2026 at 00:00 UTC */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;

/** The wind of the model's file, read once the map is there, as a flow layer at `time` */
const Wind = ({ time, playing }: { time: number; playing: boolean }) => {
  const map = useMap();
  const [fields, setFields] = useState<TimedField[]>();

  useEffect(() => {
    map?.readGrids('../../wind/gfs-wind-10m.grib2').then((grids) => setFields(windFields(grids)));
  }, [map]);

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
