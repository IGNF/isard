/**
 * A museum piece in React: the Space Shuttle Discovery as the Smithsonian scanned it (Smithsonian 3D, CC0: a
 * Draco-compressed GLB of 150,000 triangles and textures 2048 pixels across, next to the TypeScript page), at full
 * size on the apron of the Steven F. Udvar-Hazy Center, in Virginia, whose hangar keeps it; the museum and its
 * surroundings from OpenFreeMap's Liberty style as geometry (`<Geometry>`), in the light of a spring afternoon. The
 * shuttle under the cursor is picked.
 */
import { type ModelInstance, type ModelLayer, OPENFREEMAP_STYLES } from 'isard';
import { Geometry, IsardMap, Labels, Layer, VectorTiles } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

// A spring afternoon in Virginia: the shuttle's shadow on the apron
const SUN = { date: new Date('2026-04-12T19:00:00Z') };
// The scan stands on its belly along its z axis: pitched up a quarter turn, its nose to the north-east
const SHUTTLE: ModelInstance[] = [{ lonLat: [-77.4427, 38.91228], heading: 30, pitch: 90 }];

const App = () => {
  const [shuttle, setShuttle] = useState<ModelLayer>();
  const [info, setInfo] = useState(' ');
  // The shuttle 'hoverfeature' picks, within 4 CSS pixels
  const hoverPicking = useMemo(() => ({ layers: shuttle ? [shuttle] : [], radius: 4 }), [shuttle]);

  return (
    <>
      <IsardMap
        id="map"
        center={[-77.44258, 38.91236]}
        zoom={19}
        pitch={64}
        bearing={-35}
        basemap="none"
        projection="mercator"
        sun={SUN}
        hoverPicking={hoverPicking}
        onHoverFeature={({ hit }) => setInfo(hit ? 'Orbiter OV-103, Discovery: 39 flights, 1984 to 2011' : ' ')}
      >
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry roofs="generated" />
          <Labels />
        </VectorTiles>
        {/* The GLB of the TypeScript example, its URL relative to this page */}
        <Layer type="models" url="../../smithsonian/discovery.glb" instances={SHUTTLE} onLayer={setShuttle} />
      </IsardMap>
      <div className="panel">
        <h1>Space Shuttle Discovery</h1>
        <p>
          The orbiter as the Smithsonian scanned it (CC0), at full size beside the Udvar-Hazy Center's hangar, in
          Virginia. Hover it.
        </p>
        <p id="info">{info}</p>
        <p className="credit">Model: Smithsonian National Air and Space Museum, Smithsonian 3D, CC0</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
