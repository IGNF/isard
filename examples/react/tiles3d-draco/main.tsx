/**
 * 3D Tiles in Draco in React: a piece of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, Licence
 * Ouverte 2.0) around the Grand Place, its geometry compressed with Draco, over the IGN orthophoto: a layer of the map.
 */
import type { Tiles3dLayer } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const LILLE_DRACO = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v12/tiles3d/lille-draco/tileset.json';

const App = () => {
  const [mesh, setMesh] = useState<Tiles3dLayer>();
  const [stats, setStats] = useState('…');

  return (
    <>
      <IsardMap
        id="map"
        center={[3.0635, 50.6366]}
        zoom={17}
        pitch={55}
        bearing={30}
        basemap="ign-ortho"
        projection="mercator"
        onRender={() => {
          const s = mesh?.stats();

          if (s) setStats(`${s.drawn} tiles drawn, ${s.inFlight} loading, ${s.gpuMb.toFixed(0)} MB on the GPU`);
        }}
      >
        <Layer type="tiles3d" url={LILLE_DRACO} maxScreenSpaceError={8} onLayer={setMesh} />
      </IsardMap>
      <div className="panel">
        <h1>3D Tiles in Draco</h1>
        <p>
          A piece of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm) around the Grand Place, its
          geometry compressed with Draco: 232 small tiles.
        </p>
        <p>
          <output>{stats}</output>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
