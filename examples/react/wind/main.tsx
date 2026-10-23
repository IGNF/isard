/**
 * Wind in React: the wind 10 m above the ground over the whole world through a day (NOAA's GFS model, its run of 22
 * October 2026 at 00:00 UTC, every 3 hours), as particles carried by it (`<Layer type="flow" fields time>`), their
 * trails colored by its speed, on the globe. The clock's hour is a state the layer's `time` follows, as `playing`.
 */
import { flowFieldsFromImage, type TimedField } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

/** The model's run: 22 October 2026 at 00:00 UTC, its hours from there */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;

const App = () => {
  const [fields, setFields] = useState<TimedField[]>();
  const [hour, setHour] = useState(6);
  const [playing, setPlaying] = useState(true);
  const time = useMemo(() => RUN + hour * HOUR, [hour]);

  // Every degree from 0° to 359° east and from 90° north to 90° south, 9 hours; the ranges the image's bytes span
  useEffect(() => {
    flowFieldsFromImage('../../wind/gfs-wind-24h.png', {
      bounds: [0, -90, 359, 90],
      u: [-43, 35],
      v: [-37, 51],
      count: 9,
    }).then((all) => setFields(all.map((field, k) => ({ time: RUN + k * 3 * HOUR, field }))));
  }, []);

  return (
    <>
      <IsardMap id="map" center={[-30, 45]} zoom={2.4} basemap="osm-dark">
        {fields && <Layer type="flow" fields={fields} time={time} playing={playing} />}
      </IsardMap>
      <div className="panel">
        <h1>Wind</h1>
        <p>
          The wind 10 m above the ground over the whole world through a day, as particles it carries, colored by its
          speed: NOAA's GFS model, its run of 22 October 2026 at 00:00 UTC every 3 hours. Turn the clock's hour hand, or
          let the day run; zoom in on a storm.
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
