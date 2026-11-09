/**
 * three.js in the map, in React: a three.js scene drawn at its place among the layers (`isard/three`), in the '3d'
 * mode: the IGN's BD TOPO buildings (Géoplateforme WFS), raised to their height, hide the objects passing behind them.
 * The scene is laid out in metres around an anchor (x east, y north, z up), the camera the map's at each frame.
 * Through three's WebGPU renderer where the map draws through WebGPU, its WebGL renderer on the WebGL2 fallback. A
 * click names what is under it: the scene's objects picked as the map's features (`map.pickFeature`).
 */
import { IsardMap, Layer, useFrame, useMap, useMapEvent, useSource, wfs } from 'isard/react';
import { addThreeLayer, type ThreeLayer } from 'isard/three';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { ANCHOR, BOX, CAMERA, makeScene, pickedName, still } from '../../shared/threejs.ts';

type Building = { hauteur: number | null };
const height = (p: Building) => p.hauteur ?? 6;
const { scene, animate } = makeScene();

/** The scene in the map around while mounted, animated (unless `?still`); the object under a click named */
const ThreeScene = ({ onPick }: { onPick: (name: string) => void }) => {
  const map = useMap();
  const [three, setThree] = useState<ThreeLayer>();

  useEffect(() => {
    if (!map) return undefined;

    const added = addThreeLayer(map, { scene, anchor: ANCHOR, id: 'three' });

    setThree(added);

    return () => added.layer.remove();
  }, [map]);
  useFrame((time) => {
    if (still) return;
    animate(time / 1000);
    map?.requestRender();
  });
  useMapEvent('click', async ({ point }) => {
    if (map && three) onPick(pickedName(await map.pickFeature(point), three));
  });

  return null;
};

const App = () => {
  const [picked, setPicked] = useState('nothing yet');
  // The BD TOPO buildings of the box, fetched once
  const buildings = useSource(wfs<Building>('BDTOPO_V3:batiment', BOX));

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="ign-plan-grey-vector" projection="mercator">
        {buildings && <Layer type="extrusions" data={buildings} height={height} color="#d9d6cc" />}
        {/* After the buildings, as in the TypeScript example */}
        {buildings && <ThreeScene onPick={setPicked} />}
      </IsardMap>
      <div className="panel">
        <h1>three.js in the map</h1>
        <p>
          A three.js scene drawn in the map's frame, with its depth: the BD TOPO buildings hide the objects that pass
          behind them, and the objects hide the buildings. Click an object to name it.
        </p>
        <p>
          Picked: <strong>{picked}</strong>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
