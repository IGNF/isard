/**
 * Models along paths in React: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h and people
 * walking round the Arc de Triomphe, each along its path at the map's time (the layers' instances with a `path`),
 * turned along it, their animations played with the clock (`animation`: the wheels, the steps), the clock running its
 * loop again and again (`play` once the map is there). A truck clicked is followed by the camera (`position`, at each
 * `onTime`).
 */
import type { GeoMap, ModelLayer } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, INSTANCES, LOOP, STRIDE, TRUCK, WALKER, WALKING, WHEELS } from '../../shared/model-paths.ts';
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
        basemap="ign-ortho"
        projection="mercator"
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
          Milk trucks going round the Place Charles-de-Gaulle at 30 km/h, people walking round the arch, each along its
          path at the map's time.
        </p>
        <p>{followed === undefined ? 'Click a truck to follow it' : `Following truck ${followed + 1}`}</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
