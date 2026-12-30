/**
 * A polar view in React (#252): the map drawn flat in NSIDC's north polar stereographic projection
 * (`projection="EPSG:3413"`), its grid in kilometres (from `useMap`), the pointer's coordinates in it, the compass
 * facing its north.
 */

import { Control, IsardMap, useMap } from 'isard/react';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';
import { CAMERA, POLAR } from '../../shared/polar.ts';

/** The projection's grid over the map while mounted */
const Grid = () => {
  const map = useMap();

  useEffect(() => {
    const grid = map?.addCrsGrid({ crs: POLAR });

    return () => grid?.remove();
  }, [map]);

  return null;
};

const NAVIGATION = new NavigationControl({ north: POLAR });
const COORDINATES = new CoordinatesControl({ crs: POLAR, label: 'EPSG:3413' });

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} projection={POLAR}>
      <Grid />
      <Control control={NAVIGATION} position="top-right" />
      <Control control={COORDINATES} position="bottom-left" />
    </IsardMap>
    <div className="panel">
      <h1>A polar view</h1>
      <p>
        Greenland in NSIDC's polar stereographic projection (EPSG:3413), its grid in kilometres, the pointer's
        coordinates in it.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
