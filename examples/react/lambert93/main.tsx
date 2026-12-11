/**
 * Data in Lambert-93 on a Web Mercator map, in React: the Géoplateforme's PLAN IGN as served in its Lambert-93 tile
 * matrix set (2154_10cm_6_20), reprojected by the map's workers, over OpenFreeMap's basemap (or the same map in its Web
 * Mercator grid, to compare); the arrondissements of Paris from its WFS in EPSG:2154 (the collection names its CRS, the
 * layers reproject it); a GPX file: a boat trip down the Seine and its bridges. Lambert-93's grid and rectangle,
 * shaded, beside Web Mercator's grid: the two grids part away from Paris, the rectangle bends.
 */
import { CoordinatesControl, type Feature, NavigationControl, type Properties } from 'isard';
import { geoplateformeWmts, IGN_ATTRIBUTION } from 'isard/geoplateforme';
import { Control, gpx, IsardMap, Layer, useMap, useSource, wfs } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** PLAN IGN in each grid of the Géoplateforme: its layer, matrix set and format */
const GRIDS = {
  '2154_10cm_6_20': ['GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', 'image/jpeg'],
  PM: ['GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2', 'image/png'],
} as const;
type Grid = keyof typeof GRIDS;
const isGrid = (key: string): key is Grid => key in GRIDS;
const LABELS: Record<Grid, string> = { '2154_10cm_6_20': 'Lambert-93', PM: 'Web Mercator' };

/** PLAN IGN in a grid: Lambert-93 (reprojected) or Web Mercator (as the engine draws it); made once, by identity */
const plan = (matrixSet: Grid) => {
  const [layer, format] = GRIDS[matrixSet];

  return geoplateformeWmts(layer, { matrixSet, format });
};
const PLANS: Record<Grid, ReturnType<typeof geoplateformeWmts>> = {
  '2154_10cm_6_20': plan('2154_10cm_6_20'),
  PM: plan('PM'),
};

const ATTRIBUTION = { customAttribution: IGN_ATTRIBUTION };
const DASH: [number, number] = [2, 1.5];
// The waypoints' labels: above and below the river in turn, over the basemap's labels of the river
const name = (p: Properties) => String(p.name ?? '');
const timed = (p: Properties) => p.time !== undefined;
const anchor = (_: Properties, i: number): 'top' | 'bottom' => (i % 2 ? 'top' : 'bottom');
const offset = (_: Properties, i: number): [number, number] => [0, i % 2 ? 0.7 : -0.7];

/** Lambert-93's kilometric grid kept to its area of use, that area's rectangle shaded under it, and Web Mercator's grid
 * to compare, over the map around while mounted */
const L93Grid = () => {
  const map = useMap();

  useEffect(() => {
    const mercator = map?.addCrsGrid({ crs: 'EPSG:3857', color: '#c2410c', opacity: 0.8, labels: false });
    const grid = map?.addCrsGrid({ crs: 'EPSG:2154', footprint: { color: '#2563eb' } });

    return () => {
      grid?.remove();
      mercator?.remove();
    };
  }, [map]);

  return null;
};

// The compass facing Lambert-93's grid north, the pointer's coordinates in Lambert-93 (a click copies them)
const NAVIGATION = new NavigationControl({ north: 'EPSG:2154' });
const COORDINATES = new CoordinatesControl({ crs: 'EPSG:2154' });

const App = () => {
  const [grid, setGrid] = useState<Grid>('2154_10cm_6_20');
  const [opacity, setOpacity] = useState(0.6);
  // The arrondissements in Lambert-93 (their `crs` member is enough), and the GPX file
  const arrondissements = useSource(
    wfs('ADMINEXPRESS-COG.LATEST:arrondissement_municipal', [2.25, 48.83, 2.4, 48.89], { srsName: 'EPSG:2154' }),
  );
  const trip = useSource(gpx('../../lambert93/seine.gpx'));
  // The file's features, once its first layer has read it: the labels take them
  const [waypoints, setWaypoints] = useState<Feature[]>();

  return (
    <>
      <IsardMap id="map" center={[2.317, 48.8595]} zoom={13.2} projection="mercator" attributionControl={ATTRIBUTION}>
        {/* Another grid makes the layer anew, in its place under the others */}
        <Layer type="raster" {...PLANS[grid]} opacity={opacity} />
        <L93Grid />
        <Control control={NAVIGATION} position="top-right" />
        <Control control={COORDINATES} position="bottom-left" />
        {arrondissements && (
          <Layer type="lines" data={arrondissements} color="#7a2e8e" width={2.5} dash={DASH} order={1} />
        )}
        {/* The track as a line, the waypoints as discs and labels */}
        {trip && (
          <>
            <Layer
              type="lines"
              data={trip}
              color="#fff"
              width={7}
              opacity={0.9}
              order={2}
              onLayer={(layer) => void layer.whenLoaded().then(() => setWaypoints([...layer.features]))}
            />
            <Layer type="lines" data={trip} color="#1764c4" width={3.5} order={2} />
            <Layer
              type="circles"
              data={trip}
              color="#fff"
              radius={5}
              strokeColor="#1764c4"
              strokeWidth={2.5}
              order={2}
            />
            {waypoints && (
              <Layer
                type="symbols"
                data={waypoints}
                text={name}
                filter={timed}
                size={12}
                color="#0f3d7a"
                haloColor="#fff"
                haloWidth={1.5}
                anchor={anchor}
                offset={offset}
                overlap
                order={2}
              />
            )}
          </>
        )}
      </IsardMap>
      <div className="panel">
        <h1>Lambert-93 data</h1>
        <p>
          PLAN IGN served in Lambert-93, reprojected over the Web Mercator basemap; the arrondissements from a WFS in
          EPSG:2154; a GPX trip down the Seine.
        </p>
        <p>
          <span style={{ color: '#c2410c' }}>Web Mercator grid</span> ·{' '}
          <span style={{ color: '#3b4a6b' }}>Lambert-93 grid</span> ·{' '}
          <span style={{ color: '#2563eb' }}>Lambert-93 rectangle</span>
        </p>
        <p>
          {Object.keys(GRIDS)
            .filter(isGrid)
            .map((id) => (
              <button key={id} type="button" className={id === grid ? 'on' : ''} onClick={() => setGrid(id)}>
                {LABELS[id]}
              </button>
            ))}
        </p>
        <p>
          <input
            type="range"
            min={0}
            max={1}
            step={0.05}
            value={opacity}
            aria-label="Opacity of PLAN IGN"
            onChange={(e) => setOpacity(Number(e.target.value))}
          />
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
