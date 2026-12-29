/**
 * Models along paths in React: Kenney's vans driving loops of a few blocks in the 8th arrondissement
 * (OpenStreetMap's streets) and people walking round the Arc de Triomphe, each along its path at the map's time (the
 * layers' instances with a `path`), turned along it, their animations played with the clock (`animation`: the wheels,
 * the steps), the clock running its loop again and again (`play` once the map is there). A van clicked is followed by
 * the camera (`follow`). Over a 3D vector map: OpenFreeMap's Liberty style as geometry, its
 * buildings raised (the arch among them), the trees, lamps and street names.
 */
import { type GeoMap, type ModelLayer, OPENFREEMAP_STYLES } from 'isard';
import { Geometry, IsardMap, Labels, Lamps, Layer, Trees, VectorTiles } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, CROWN, INSTANCES, LOOP, STRIDE, VAN, WALKER, WALKING, WHEELS } from '../../shared/model-paths.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const map = useRef<GeoMap>(undefined);
  const vans = useRef<ModelLayer>(undefined);
  const [followed, setFollowed] = useState<number>();

  return (
    <>
      <IsardMap
        ref={map}
        id="map"
        {...CAMERA}
        time={0}
        basemap="none"
        onLoad={(created) => created.play({ range: [0, LOOP], speed: 1 })}
        onClick={async ({ point }) => {
          const layer = vans.current;
          const hit = layer && (await map.current?.pickFeature(point, { layers: [layer], radius: 6 }));

          // The camera behind the van picked, as it drives; elsewhere, free again
          map.current?.follow(hit ? layer : undefined, hit?.index);
          setFollowed(hit?.index);
        }}
      >
        {/* The city as geometry: the buildings with roofs generated from their outlines; its trees, lamps and names */}
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry roofs="generated" />
          <Trees colors={{ crown: CROWN }} />
          <Lamps />
          <Labels />
        </VectorTiles>
        <Layer
          type="models"
          url={VAN}
          instances={INSTANCES}
          animation={WHEELS}
          onLayer={(layer) => {
            vans.current = layer;
          }}
        />
        <Layer type="models" url={WALKER} instances={WALKING} animation={STRIDE} />
      </IsardMap>
      <div className="panel">
        <h1>Models along paths</h1>
        <p>
          Vans driving loops of a few blocks along the streets, people walking round the arch, each along its path at
          the map's time.
        </p>
        <p>{followed === undefined ? 'Click a van to follow it' : `Following van ${followed + 1}`}</p>
        <p className="credit">Walkers: Cesium Man, © 2017 Cesium, CC BY 4.0. Vans: Kenney (Car Kit), CC0.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
