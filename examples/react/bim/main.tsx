/**
 * A BIM building in React: a COLLADA model (iTowns' sample building, exported from Blender) read into a glTF binary
 * in the page (`loadCollada` of `isard/formats`) once, then given to a models `<Layer>` (`data`) on the IGN's
 * orthophotos and relief, turned to lie along the orthophoto's building.
 */
import type { ModelInstance } from 'isard';
import { loadCollada } from 'isard/formats';
import { IsardMap, Layer } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const BUILDING = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae';

// On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
const INSTANCES: ModelInstance[] = [{ lonLat: [4.2165, 44.844], heading: 36, scale: 1.2 }];

const App = () => {
  const [data, setData] = useState<Uint8Array<ArrayBuffer>>();

  useEffect(() => {
    loadCollada(BUILDING).then(setData).catch(console.error);
  }, []);

  return (
    <>
      <IsardMap
        id="map"
        center={[4.2165, 44.8441]}
        zoom={18.2}
        pitch={60}
        bearing={180}
        basemap="ign-ortho"
        terrain="ign"
      >
        {data && <Layer type="models" data={data} instances={INSTANCES} />}
      </IsardMap>
      <div className="panel">
        <h1>A BIM building</h1>
        <p>
          A building modelled in COLLADA (iTowns' sample, exported from Blender) read into glTF in the page and set on
          the IGN's orthophotos and relief, on the plateau of the Mézenc: its walls, floors, glass and railings in their
          materials. Turn and tilt the map.
        </p>
        <p className="credit">{data ? `${Math.round(data.byteLength / 1024)} KB of glTF` : 'Reading…'}</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
