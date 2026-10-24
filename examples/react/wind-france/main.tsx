/**
 * Wind over France in React: the wind 10 m above the ground from Météo-France's AROME (its run of 24 October 2026 at
 * 15:00 UTC every 3 hours, every 0.025°, CCSDS-packed in GRIB2) read in a worker (`map.readGrids`, in a small component
 * once the map is there), as particles carried by it (`<Layer type="flow" fields time>`). The clock's hour is a state
 * the layer's `time` follows, as `playing`.
 */
import { type TimedField, windFields } from 'isard';
import { IsardMap, Layer, useMap } from 'isard/react';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Clock } from '../../shared/Clock.tsx';
import { element } from '../../shared/page.ts';

/** The model's run: 24 October 2026 at 15:00 UTC */
const DAY = Date.UTC(2026, 9, 24);
const HOUR = 3_600_000;

/** The wind of the model's file, read once the map is there, as a flow layer at `time` */
const Wind = ({ time, playing }: { time: number; playing: boolean }) => {
  const map = useMap();
  const [fields, setFields] = useState<TimedField[]>();

  useEffect(() => {
    map?.readGrids('../../wind-france/arome-wind-10m.grib2').then((grids) => setFields(windFields(grids)));
  }, [map]);

  return fields ? <Layer type="flow" fields={fields} time={time} playing={playing} density={80} speed={45} /> : null;
};

const App = () => {
  const [hour, setHour] = useState(18);
  const [playing, setPlaying] = useState(true);
  const time = useMemo(() => DAY + hour * HOUR, [hour]);

  return (
    <>
      <IsardMap id="map" center={[2.4, 46.4]} zoom={5.4} basemap="osm-dark">
        <Wind time={time} playing={playing} />
      </IsardMap>
      <div className="panel">
        <h1>Wind over France</h1>
        <p>
          The wind 10 m above the ground over France, as particles it carries, colored by its speed: Météo-France's
          AROME model, its run of 24 October 2026 at 15:00 UTC every 3 hours, every 2.5 km, read from its GRIB2 file
          (CCSDS-packed). Turn the clock's hour hand between 15:00 and 21:00, or let the day run; zoom in on the Alps or
          the coasts.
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
        <Clock hour={hour} label="24 October (UTC)" onChange={setHour} />
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
