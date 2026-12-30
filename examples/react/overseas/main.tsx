/**
 * Overseas in UTM in React: a French overseas territory drawn flat in its own grid (`projection="EPSG:5490"`, the
 * Antilles' UTM 20 N; French Guiana's, Réunion's, Mayotte's): PLAN IGN over the IGN's relief, the grid's kilometres,
 * the pointer's coordinates in it, the compass facing its north. Another territory, another page: the map made in its
 * projection.
 */
import type { TransverseProjection } from 'isard';
import { IGN_ATTRIBUTION } from 'isard/geoplateforme';
import { Control, IsardMap, useMap } from 'isard/react';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { TERRITORIES, territoryOf } from '../../shared/overseas.ts';
import { element } from '../../shared/page.ts';

const NAME = territoryOf(location.search);
const TERRITORY = TERRITORIES[NAME];
const TERRAIN = { model: 'ign', exaggeration: 1.5 } as const;
const ATTRIBUTION = { customAttribution: IGN_ATTRIBUTION };
/** The compass facing the grid's north, the pointer's coordinates in it */
const CONTROLS = {
  navigation: new NavigationControl({ visualizePitch: true, north: TERRITORY.projection }),
  coordinates: new CoordinatesControl({ crs: TERRITORY.projection }),
};

/** The grid's kilometres over the map, while it is there */
const Grid = ({ crs }: { crs: TransverseProjection }) => {
  const map = useMap();

  useEffect(() => {
    const grid = map?.addCrsGrid({ crs });

    return () => grid?.remove();
  }, [map, crs]);

  return null;
};

const App = () => {
  const { projection, center, zoom, pitch, bearing } = TERRITORY;

  return (
    <>
      <IsardMap
        id="map"
        center={center}
        zoom={zoom}
        pitch={pitch}
        bearing={bearing}
        projection={projection}
        basemap="ign-plan"
        terrain={TERRAIN}
        attributionControl={ATTRIBUTION}
      >
        <Grid crs={projection} />
        <Control control={CONTROLS.navigation} position="top-right" />
        <Control control={CONTROLS.coordinates} position="bottom-left" />
      </IsardMap>
      <div className="panel">
        <h1>Overseas in UTM</h1>
        <p>
          A French overseas territory drawn flat in its own grid, a UTM zone, as the IGN maps it: PLAN IGN over the
          relief, the grid's kilometres, the pointer's coordinates in it, the compass facing its north.
        </p>
        <p>
          <select
            aria-label="Territory"
            value={NAME}
            onChange={(event) => {
              location.search = `?territory=${event.target.value}`;
            }}
          >
            {Object.entries(TERRITORIES).map(([key, t]) => (
              <option key={key} value={key}>
                {t.name}
              </option>
            ))}
          </select>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
