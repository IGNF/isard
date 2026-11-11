/**
 * NITF images in React (#267): Briançon in two NITF files, each image placed by its corners as a raster layer
 * (`map.addNitf`, from `useMap`), the file shown a state: a CADRG-like frame of PLAN IGN (vector quantization), or
 * IGN's ortho in JPEG blocks.
 */
import type { RasterLayer } from 'isard';
import { IsardMap, useMap } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, FILES, type FileKind, IGN, KINDS, NAMES } from '../../shared/nitf.ts';
import { element } from '../../shared/page.ts';

/** Layers taken off the map */
const remove = (layers: RasterLayer[]) => {
  layers.forEach((layer) => {
    layer.remove();
  });
};

/** The file of `kind` on the map while mounted */
const Nitf = ({ kind }: { kind: FileKind }) => {
  const map = useMap();

  useEffect(() => {
    if (!map) return undefined;

    const added: { layers: RasterLayer[]; gone?: boolean } = { layers: [] };

    void map.addNitf({ url: FILES[kind], attribution: IGN }).then((layers) => {
      added.layers = layers;
      if (added.gone) remove(layers);
    });

    return () => {
      added.gone = true;
      remove(added.layers);
    };
  }, [map, kind]);

  return null;
};

const App = () => {
  const [kind, setKind] = useState<FileKind>('cadrg');

  return (
    <>
      <IsardMap id="map" {...CAMERA} projection="mercator">
        <Nitf kind={kind} />
      </IsardMap>
      <div className="panel">
        <h1>NITF images</h1>
        <p>
          Briançon in two NITF files, each image placed by its corners: a CADRG-like frame of PLAN IGN (vector
          quantization), or IGN's ortho in JPEG blocks.
        </p>
        <p className="buttons">
          {KINDS.map((k) => (
            <button key={k} type="button" className={k === kind ? 'on' : undefined} onClick={() => setKind(k)}>
              {NAMES[k]}
            </button>
          ))}
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
