/**
 * A BIM building in React: a COLLADA model (iTowns' sample building, exported from Blender) given to a models
 * `<Layer>` (`url`, `format="collada"`: the layer reads it) on the IGN's
 * orthophotos and relief, turned to lie along the orthophoto's building. The buttons drape the orthophotos on it
 * (`drape`): a `<Layer type="raster" ground={false}>` (drawn on the model only), its handle from `onLayer` in a state,
 * the drape kept the same object from one render to the next (`useMemo`).
 */
import { type Drape, geoplateformeWmts, type ModelInstance, type RasterLayer } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const BUILDING = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae';

// On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
const INSTANCES: ModelInstance[] = [{ lonLat: [4.2165, 44.844], heading: 36, scale: 1.2 }];

/** Off the ground: drawn on the model it is draped on only */
const ORTHO = geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false });

/** What each button drapes: nothing, the faces looking up, every face */
type Faces = 'none' | 'roofs' | 'all';
const BUTTONS: [Faces, string][] = [
  ['none', 'None'],
  ['roofs', 'Roofs'],
  ['all', 'All faces'],
];

const App = () => {
  const [ortho, setOrtho] = useState<RasterLayer>();
  const [faces, setFaces] = useState<Faces>('none');
  const drape = useMemo<Drape | undefined>(
    () => (ortho && faces !== 'none' ? { raster: ortho, faces: faces === 'all' ? 'all' : 'up' } : undefined),
    [ortho, faces],
  );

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
        <Layer type="raster" {...ORTHO} onLayer={setOrtho} />
        <Layer type="models" url={BUILDING} format="collada" instances={INSTANCES} drape={drape} />
      </IsardMap>
      <div className="panel">
        <h1>A BIM building</h1>
        <p>
          A building modelled in COLLADA (iTowns' sample, exported from Blender) read by the models layer and set on the
          IGN's orthophotos and relief, on the plateau of the Mézenc: its walls, floors, glass and railings in their
          materials. Turn and tilt the map.
        </p>
        <p>The orthophotos draped on it:</p>
        <p>
          {BUTTONS.map(([name, label]) => (
            <button key={name} type="button" className={faces === name ? 'on' : ''} onClick={() => setFaces(name)}>
              {label}
            </button>
          ))}
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
