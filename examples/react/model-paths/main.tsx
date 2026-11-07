/**
 * Models along paths in React: Cesium's milk trucks driving loops of a few blocks in the 8th arrondissement
 * (OpenStreetMap's streets) and people walking round the Arc de Triomphe, each along its path at the map's time (the
 * layers' instances with a `path`), turned along it, their animations played with the clock (`animation`: the wheels,
 * the steps), the clock running its loop again and again (`play` once the map is there). A truck clicked is followed by
 * the camera (`position`, at each `onTime`). Over a 3D vector map: OpenFreeMap's Liberty style as geometry, its
 * buildings raised (the arch among them), the trees, lamps and street names.
 */
import { type GeoMap, type ModelLayer, OPENFREEMAP_STYLES } from 'isard';
import { Geometry, IsardMap, Labels, Lamps, Layer, Trees, VectorTiles } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, CROWN, INSTANCES, LOOP, STRIDE, TRUCK, WALKER, WALKING, WHEELS } from '../../shared/model-paths.ts';
import { element } from '../../shared/page.ts';

const App = () => {
  const map = useRef<GeoMap>(undefined);
  const trucks = useRef<ModelLayer>(undefined);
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
          const layer = trucks.current;
          const hit = layer && (await map.current?.pickFeature(point, { layers: [layer], radius: 6 }));

          setFollowed(hit?.index);
        }}
        onTime={() => {
          const at = followed === undefined ? undefined : trucks.current?.position(followed);

          if (at) map.current?.setCamera({ center: at.lonLat, bearing: at.heading });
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
          url={TRUCK}
          instances={INSTANCES}
          animation={WHEELS}
          onLayer={(layer) => {
            trucks.current = layer;
          }}
        />
        <Layer type="models" url={WALKER} instances={WALKING} animation={STRIDE} />
      </IsardMap>
      <div className="panel">
        <h1>Models along paths</h1>
        <p>
          Milk trucks driving loops of a few blocks along the streets, people walking round the arch, each along its
          path at the map's time.
        </p>
        <p>{followed === undefined ? 'Click a truck to follow it' : `Following truck ${followed + 1}`}</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
