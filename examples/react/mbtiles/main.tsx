/**
 * Tiles carried in MBTiles files in React (#267): Briançon's area as PLAN IGN's images and as OpenFreeMap's vector
 * tiles, each file read in place by range requests (`map.addMbtiles`, from `useMap`), the file shown a state.
 */
import type { RasterLayer, VectorTiles } from 'isard';
import { IsardMap, useMap } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, FILES, type FileKind, KINDS, NAMES } from '../../shared/mbtiles.ts';
import { element } from '../../shared/page.ts';

/** The file of `kind` on the map while mounted */
const Mbtiles = ({ kind }: { kind: FileKind }) => {
  const map = useMap();

  useEffect(() => {
    if (!map) return undefined;

    const added: { layer?: RasterLayer | VectorTiles; gone?: boolean } = {};

    void map.addMbtiles({ url: FILES[kind] }).then((layer) => {
      if (added.gone) layer.remove();
      else added.layer = layer;
    });

    return () => {
      added.gone = true;
      added.layer?.remove();
    };
  }, [map, kind]);

  return null;
};

const App = () => {
  const [kind, setKind] = useState<FileKind>('images');

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="none" projection="mercator">
        <Mbtiles kind={kind} />
      </IsardMap>
      <div className="panel">
        <h1>Tiles in MBTiles</h1>
        <p>
          Briançon's area carried in two MBTiles files, read in place by range requests: PLAN IGN's images, or
          OpenFreeMap's vector tiles.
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
