/**
 * An ortho on the city's roofs in React: the IGN's orthophotos draped on the roofs of the buildings of OpenFreeMap's
 * Liberty, drawn as geometry (`<Geometry>`), around the Louvre. The orthophotos a `<Layer type="raster"
 * ground={false}>` (drawn on the buildings only), its handle from `onLayer` in a state, the buildings' `drape` by the
 * button chosen (kept the same object from one render to the next: `useMemo`).
 */
import { type Drape, geoplateformeWmts, OPENFREEMAP_STYLES, type RasterLayer } from 'isard';
import { Geometry, IsardMap, Labels, Layer, VectorTiles } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** Off the ground: drawn on the buildings it is draped on only */
const ORTHO = geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false });

/** The buildings opaque: the style's let the streets and their labels show through them */
const OPAQUE = { 'building-3d': { 'fill-extrusion-opacity': 1 } };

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
  const drape = useMemo<Drape | undefined>(
    () => (ortho && faces !== 'none' ? { raster: ortho, faces: faces === 'all' ? 'all' : 'up' } : undefined),
    [ortho, faces],
  );

  return (
    <>
      <IsardMap id="map" center={[2.3376, 48.8606]} zoom={16.8} pitch={55} bearing={30} basemap="none">
        <Layer type="raster" {...ORTHO} onLayer={setOrtho} />
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          {/* The buildings with roofs generated from their outlines (the tiles have no roof shapes) */}
          <Geometry roofs="generated" paint={OPAQUE} drape={drape} />
          <Labels />
        </VectorTiles>
      </IsardMap>
      <div className="panel">
        <h1>An ortho on the city's roofs</h1>
        <p>The IGN's orthophotos draped on the roofs of the vector basemap's buildings around the Louvre.</p>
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
