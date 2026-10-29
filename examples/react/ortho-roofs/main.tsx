/**
 * An ortho on the roofs in React: the IGN's orthophotos draped on the roofs of Bâtiments 3D (a beta) around the Opéra,
 * over the Plan IGN on the ground. The orthophotos a `<Layer type="raster" ground={false}>` (drawn on the buildings
 * only), its handle from `onLayer` in a state, the buildings' `drape` by the button chosen (kept the same object from
 * one render to the next: `useMemo`).
 */
import { batiments3d, geoplateformeWmts, type RasterLayer, type Tiles3dDrape } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes */
const IGN_RELIEF = { model: 'ign' } as const;

/** Off the ground: drawn on the buildings it is draped on only */
const ORTHO = geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false });

const BUILDINGS = batiments3d({ color: '#d0d0d0' });

/** What each button drapes: the roofs, every face, nothing */
type Faces = 'roofs' | 'all' | 'none';
const BUTTONS: [Faces, string][] = [
  ['roofs', 'Roofs'],
  ['all', 'All faces'],
  ['none', 'None'],
];

const App = () => {
  const [ortho, setOrtho] = useState<RasterLayer>();
  const [faces, setFaces] = useState<Faces>('roofs');
  const drape = useMemo<Tiles3dDrape | undefined>(
    () => (ortho && faces !== 'none' ? { raster: ortho, faces: faces === 'all' ? 'all' : 'up' } : undefined),
    [ortho, faces],
  );

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3322, 48.8705]}
        zoom={17.3}
        pitch={55}
        bearing={-20}
        basemap="ign-plan"
        terrain={IGN_RELIEF}
      >
        <Layer type="raster" {...ORTHO} onLayer={setOrtho} />
        <Layer type="tiles3d" {...BUILDINGS} drape={drape} />
      </IsardMap>
      <div className="panel">
        <h1>An ortho on the roofs</h1>
        <p>The IGN's orthophotos draped on the roofs of Bâtiments 3D around the Opéra, the Plan IGN on the ground.</p>
        <p>
          {BUTTONS.map(([name, label]) => (
            <button key={name} type="button" className={faces === name ? 'on' : ''} onClick={() => setFaces(name)}>
              {label}
            </button>
          ))}
        </p>
        <p className="note">Bâtiments 3D is a beta of the IGN, shown here to test implementations.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
