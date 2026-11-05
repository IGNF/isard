/**
 * A raster within an area in React: the coastal chart at sea, over the orthophotos the land keeps (the layer's `mask`,
 * the communes of the coast its polygons, the chart outside them); its edge follows the coast at any zoom. A button
 * turns the mask over, a state: the layer kept, its mask changed (`setMask`).
 */
import type { FeatureCollection } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, CHART, land } from '../../shared/raster-mask.ts';

const App = () => {
  const [polygons, setPolygons] = useState<FeatureCollection>();
  const [outside, setOutside] = useState(true);
  // The same object from one render to the next: a new one is a change
  const mask = useMemo(() => polygons && { polygons, outside }, [polygons, outside]);

  useEffect(() => {
    land().then(setPolygons, reportError);
  }, []);

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="ign-ortho" projection="mercator">
        {mask && <Layer {...CHART} type="raster" mask={mask} />}
      </IsardMap>
      <div className="panel">
        <h1>A raster within an area</h1>
        <p>
          Around Saint-Malo, the coastal chart of the SHOM and the IGN at sea, the orthophotos on land: the chart is
          masked by the communes of the coast.
        </p>
        <button type="button" onClick={() => setOutside((o) => !o)}>
          {outside ? 'The chart on the land' : 'The chart at sea'}
        </button>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
