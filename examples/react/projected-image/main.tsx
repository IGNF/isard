/**
 * A photo thrown onto the scene in React: Robot8A's photo of the Hôtel de Ville of Paris (Panoramax, 2024, CC BY-SA
 * 4.0) thrown onto the BD TOPO's buildings from where it was taken (`addProjectedImage` once the map is there, its
 * camera), on the front it shows and hidden where the camera does not see.
 */
import { type BdTopoBuilding, bdtopoRoofs } from 'isard';
import { IsardMap, Layer, useSource, wfs } from 'isard/react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { AROUND, CAMERA, PHOTO, VIEW } from '../../shared/projected-image.ts';

// Outside the component: the same functions at each render, the layer not updated for them
const ROOFS = bdtopoRoofs();

const App = () => {
  // The BD TOPO buildings round the square, fetched once
  const buildings = useSource(wfs<BdTopoBuilding>('BDTOPO_V3:batiment', AROUND));

  return (
    <>
      <IsardMap
        id="map"
        {...VIEW}
        basemap="ign-ortho"
        projection="mercator"
        onLoad={(map) => void map.addProjectedImage({ image: PHOTO, camera: CAMERA })}
      >
        {buildings && <Layer type="extrusions" data={buildings} {...ROOFS} color="#e8e2d4" />}
      </IsardMap>
      <div className="panel">
        <h1>A photo thrown onto the scene</h1>
        <p>
          A photo of the Hôtel de Ville thrown onto the buildings from where it was taken (Robot8A, Panoramax, CC BY-SA
          4.0).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
