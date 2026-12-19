/**
 * Cloud-Optimized GeoTIFF in React: the Mont Blanc from two COGs read as they are, without a tile server. A
 * `<Layer type="raster">` of a `.tif` reads its head, then the tiles of the overview of the view's pixel size by range
 * requests, decoded in the workers and reprojected into Web Mercator by the engine: an image of Sentinel-2 in true
 * colors (UTM 31N, 10 m, 330 MB), or the altitudes of the Copernicus DEM colored by a `ramp` (the buttons change it, a
 * new layer for each). The relief is that DEM too (`terrain` of a `.tif`).
 */
import { IsardMap, Layer } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, DEM, LAYERS } from '../../shared/cog.ts';
import { element } from '../../shared/page.ts';

// Made once: the props of the map are compared by identity
const TERRAIN = { url: DEM };

const App = () => {
  const [shown, setShown] = useState(0);
  const raster = LAYERS[shown]?.raster;

  return (
    <>
      <IsardMap id="map" {...CAMERA} basemap="osm-positron" terrain={TERRAIN} projection="mercator">
        {raster && <Layer key={shown} type="raster" {...raster} />}
      </IsardMap>
      <div className="panel">
        <h1>Cloud-Optimized GeoTIFF</h1>
        <p>
          The Mont Blanc from two COGs read by range requests, no tile server: an image of Sentinel-2 (UTM, 330 MB) over
          the relief of the Copernicus DEM (floats in longitudes and latitudes), or the DEM's altitudes colored.
        </p>
        <p className="buttons">
          {LAYERS.map(({ name }, i) => (
            <button key={name} type="button" className={i === shown ? 'on' : undefined} onClick={() => setShown(i)}>
              {name}
            </button>
          ))}
        </p>
        <p className="credit">Copernicus Sentinel-2 (ESA); Copernicus DEM GLO-30 (ESA, Airbus), OpenTopography.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
