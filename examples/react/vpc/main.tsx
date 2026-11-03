/**
 * A virtual point cloud in React: four tiles of the IGN's LiDAR HD in the heart of Paris (4 km², some 64 million
 * points, Licence Ouverte), four COPC files on the Géoplateforme listed in a Virtual Point Cloud (`paris.vpc`: a STAC
 * ItemCollection, as PDAL wrench and QGIS write it, each file with its box). A `<Layer type="pointcloud">` of its URL
 * reads it and opens the files in view, those nearest the center first, traversed as one: one point budget, one level
 * of detail. Colored by class, with Eye-Dome Lighting. The counters say what is drawn (`onRender`).
 */
import type { PointCloudLayer } from 'isard';
import { IsardMap, Layer } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, counters } from '../../shared/vpc.ts';

const App = () => {
  const [cloud, setCloud] = useState<PointCloudLayer>();
  const [stats, setStats] = useState('…');

  return (
    <>
      <IsardMap
        id="map"
        {...CAMERA}
        basemap="ign-ortho"
        terrain="ign"
        projection="mercator"
        onRender={() => setStats(counters(cloud?.stats()))}
      >
        <Layer type="pointcloud" url="../../vpc/paris.vpc" colorBy="classification" edl onLayer={setCloud} />
      </IsardMap>
      <div className="panel">
        <h1>A virtual point cloud</h1>
        <p>
          Four tiles of the IGN's LiDAR HD in the heart of Paris, four COPC files listed in a Virtual Point Cloud (
          <code>paris.vpc</code>) and read as one: the files in view opened, one point budget for all.
        </p>
        <p>
          <output>{stats}</output>
        </p>
        <p className="credit">LiDAR HD, IGN (Licence Ouverte).</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
