/**
 * A time for the map in React: the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the
 * 1950s to Disneyland Paris and the town of Val d'Europe. The raster follows the map's time (the layer's `time`:
 * `{time}` in its URL the period's layer), the time control runs the clock over 76 years (`<Control>` of a
 * `TimeControl`, `play` once the map is there).
 */
import { IGN_ATTRIBUTION } from 'isard';
import { Control, IsardMap, Layer } from 'isard/react';
import { TimeControl } from 'isard/ui';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, HOLD, label, ORTHOS, START, STEPS } from '../../shared/time-series.ts';

const CONTROL = new TimeControl({ steps: STEPS, hold: HOLD, format: label });

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} time={START} projection="mercator" onLoad={(map) => map.play()}>
      <Layer {...ORTHOS} attribution={IGN_ATTRIBUTION} type="raster" />
      <Control control={CONTROL} position="bottom-left" />
    </IsardMap>
    <div className="panel">
      <h1>A map in time</h1>
      <p>
        The IGN's orthophotos over Marne-la-Vallée through the decades: the fields of the 1950s, Disneyland Paris opened
        in 1992, the town of Val d'Europe around it. Play or drag the time.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
