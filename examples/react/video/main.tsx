/**
 * A video in the scene in React: MDN's sample video (CC0) thrown onto the Hôtel de Ville of Paris from the middle of
 * its square, as a projector would at a show (`addVideo` once the map is there, its camera): on the building's front
 * and the square the projector sees, the BD TOPO's buildings raised so that they catch it and hide what lies behind
 * them; and on a screen standing in the square (its corners), hidden behind what stands before it.
 */
import { type BdTopoBuilding, bdtopoRoofs } from 'isard';
import { IsardMap, Layer, useSource, wfs } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { AROUND, CAMERA, PROJECTOR, SCREEN, VIDEO } from '../../shared/video.ts';

// Outside the component: the same functions at each render, the layer not updated for them
const ROOFS = bdtopoRoofs();

const App = () => {
  // The BD TOPO buildings round the square, fetched once
  const buildings = useSource(wfs<BdTopoBuilding>('BDTOPO_V3:batiment', AROUND));

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        basemap="ign-ortho"
        projection="mercator"
        onLoad={(map) => {
          map.addVideo({ video: VIDEO, camera: PROJECTOR });
          map.addVideo({ video: VIDEO, corners: SCREEN });
        }}
      >
        {buildings && <Layer type="extrusions" data={buildings} {...ROOFS} color="#e8e2d4" />}
      </IsardMap>
      <div className="panel">
        <h1>A video in the scene</h1>
        <p>
          A video thrown onto the Hôtel de Ville from the middle of its square, hidden where the projector does not see,
          and on a screen standing in it.
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
