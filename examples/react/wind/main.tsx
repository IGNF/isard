/**
 * Wind in React: the wind 10 m above the ground over the whole world (NOAA's GFS model, 22 October 2026 at 00:00
 * UTC), as particles carried by it (`<Layer type="flow">`), their trails colored by its speed, on the globe. The field
 * is an image read once (`flowFieldFromImage`); `playing` is a state the layer follows.
 */
import { type FlowField, flowFieldFromImage } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const App = () => {
  const [field, setField] = useState<FlowField>();
  const [playing, setPlaying] = useState(true);

  // Every half degree from 0° to 359.5° east and from 90° north to 90° south; the ranges the image's bytes span (m/s)
  useEffect(() => {
    flowFieldFromImage('../../wind/gfs-wind.png', { bounds: [0, -90, 359.5, 90], u: [-41, 36], v: [-47, 41] }).then(
      setField,
    );
  }, []);

  return (
    <>
      <IsardMap id="map" center={[-30, 45]} zoom={2.4} basemap="osm-dark">
        {field && <Layer type="flow" field={field} playing={playing} />}
      </IsardMap>
      <div className="panel">
        <h1>Wind</h1>
        <p>
          The wind 10 m above the ground over the whole world, as particles it carries, colored by its speed: NOAA's GFS
          model, 22 October 2026 at 00:00 UTC. Zoom in on a storm, turn the globe.
        </p>
        <p>
          <button type="button" onClick={() => setPlaying((p) => !p)}>
            {playing ? '❚❚ Pause' : '▶ Play'}
          </button>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
