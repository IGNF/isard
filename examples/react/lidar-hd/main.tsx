/**
 * LiDAR HD over France in React: the IGN's survey of the whole country, finer as the camera comes down. From the
 * whole country to zoom 14, its surface model shaded (a `<Layer type="raster">` of the Géoplateforme's WMTS) under
 * the survey's footprints (`<VectorTiles style={LIDAR_HD_FOOTPRINTS.blocks}>` with a `<Raster>`, and its `tiles`); from
 * zoom 14, the points of the tiles of a square kilometre around the center (a `<Layer type="pointcloud">` of
 * `lidarHd()`: their COPC files opened as the camera moves, the nearest first, traversed as one). The counters say
 * what is drawn (`onRender`).
 */
import {
  type GeoMap,
  geoplateformeWmts,
  IGN_ATTRIBUTION,
  LIDAR_HD_FOOTPRINTS,
  lidarHd,
  type PointCloudLayer,
} from 'isard';
import { IsardMap, Layer, Raster, VectorTiles } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { level, PLACES, POINTS_ZOOM, SURFACE, SURFACE_SET } from '../../shared/lidar-hd.ts';
import { element } from '../../shared/page.ts';

// Made once: the props of a layer are compared by identity
const SURFACE_LAYER = geoplateformeWmts(SURFACE, { matrixSet: SURFACE_SET, opacity: 0.85 });
const LIDAR_HD = lidarHd({ minZoom: POINTS_ZOOM });

const App = () => {
  const map = useRef<GeoMap>(undefined);
  const [cloud, setCloud] = useState<PointCloudLayer>();
  const [status, setStatus] = useState('…');

  return (
    <>
      <IsardMap
        ref={map}
        id="map"
        center={[2.6, 46.6]}
        zoom={5.4}
        basemap="ign-plan-grey"
        terrain="ign"
        projection="mercator"
        onRender={() => {
          const camera = map.current?.getCamera();
          const s = cloud?.stats();

          if (camera) setStatus(level(camera.zoom, camera.center[1], s && 'files' in s ? s : { points: 0, files: 0 }));
        }}
      >
        <Layer type="raster" {...SURFACE_LAYER} />
        <VectorTiles style={LIDAR_HD_FOOTPRINTS.blocks} attribution={IGN_ATTRIBUTION}>
          <Raster />
        </VectorTiles>
        <VectorTiles style={LIDAR_HD_FOOTPRINTS.tiles} attribution={IGN_ATTRIBUTION}>
          <Raster minZoom={11} />
        </VectorTiles>
        <Layer type="pointcloud" {...LIDAR_HD} onLayer={setCloud} />
      </IsardMap>
      <div className="panel">
        <h1>LiDAR HD over France</h1>
        <p>
          The IGN's survey of the whole country, finer as you come down: its surface model shaded, then from zoom 14 the
          points of the tiles around the center, loaded as you move.
        </p>
        <p className="buttons">
          {PLACES.map(({ name, ...camera }) => (
            <button key={name} type="button" onClick={() => map.current?.flyTo(camera)}>
              {name}
            </button>
          ))}
        </p>
        <p>
          <output>{status}</output>
        </p>
        <p className="credit">LiDAR HD, IGN (Licence Ouverte).</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
