/**
 * Panoramas in React: the oriented images of a vehicle's cameras (an immersive sample of Paris, rue Servandoni)
 * projected onto the scene around the panorama shown, the BD TOPO buildings raised to take them. From above, the
 * panorama colors its street; the page starts walking in, the eye at the cameras: the drag turns it, the wheel goes to
 * the nearest panorama ahead (or behind), a click on the street to the one nearest to the point clicked, Z and S to the
 * next and the previous ones. The panoramas a `<Panoramas>` (walked in from the start: `enter`), the buildings a source
 * of their own (`source`, `useSource`).
 */
import { bdtopoBuildings, type Panoramas as PanoramasHandle } from 'isard';
import { IsardMap, Layer, Panoramas, source, useSource } from 'isard/react';
import { useReducer, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const SAMPLE = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/immersive/exampleParis1';

/** The panoramas: the images, the vehicle's positions and attitudes, the cameras' calibration */
const PANORAMAS = {
  url: 'https://www.itowns-project.org/itowns-sample-data-small/images/140616/Paris-140616_0740-{cameraId}-00001_0000{panoId}.jpg',
  orientationsUrl: `${SAMPLE}/panoramicsMetaDataParis.geojson`,
  calibrationUrl: `${SAMPLE}/cameraCalibration.json`,
  backgroundDistance: 1200,
};
/** Walked in from the start, straight in the street, at the first panorama */
const START = { index: 0 };
/** The BD TOPO buildings the panoramas are projected onto */
const BUILDINGS = source('bdtopo', () => bdtopoBuildings([2.331, 48.847, 2.338, 48.853], { defaultHeight: 10 }));

const App = () => {
  // Fetched once
  const buildings = useSource(BUILDINGS);

  const [panoramas, setPanoramas] = useState<PanoramasHandle>();
  const [walking, setWalking] = useState(true);
  // The panorama shown changes in the map (a click, a key, the wheel): read again after them
  const [, refresh] = useReducer((n: number) => n + 1, 0);
  const pano = panoramas?.current;

  const toggle = async () => {
    if (!panoramas) return;
    // Read before `exit`, which shows none
    const index = panoramas.current?.index ?? 0;

    setWalking(!walking);
    if (walking) {
      panoramas.exit();
      await panoramas.show(index);
    } else await panoramas.enter({ index });
    refresh();
  };

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3346, 48.8505]}
        zoom={18.6}
        pitch={60}
        bearing={176}
        preset="ign-3d"
        // The panorama shown read again once the eye stops: a click, the wheel, Z and S walk the street
        onMoveEnd={refresh}
      >
        {buildings && (
          <>
            <Layer {...buildings} type="extrusions" />
            <Panoramas {...PANORAMAS} enter={START} onLoad={setPanoramas} />
          </>
        )}
      </IsardMap>
      <div className="panel">
        <h1>Panoramas</h1>
        <p>Street-level images of Paris projected onto the BD TOPO buildings.</p>
        <p>
          Drag to look around, the wheel to walk along the street (or click it), Z and S for the next and the previous
          panoramas.
        </p>
        <p>
          <button type="button" onClick={toggle}>
            {walking ? 'Leave' : 'Walk in'}
          </button>{' '}
          <span>{pano && panoramas ? `panorama ${pano.index + 1} of ${panoramas.list.length}` : ''}</span>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
