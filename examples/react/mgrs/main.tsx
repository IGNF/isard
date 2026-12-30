/**
 * Positions in MGRS, in React: the MGRS grid over the map (`map.addMgrsGrid`), its 100 km squares named far out, its
 * 10 km and 1 km lines labelled with their kilometres closer in; the pointer's position in MGRS (a click copies it);
 * the search box reading one as well as a place's name; a position read with `fromMgrs` and written with `toMgrs`.
 */
import { fromMgrs, toMgrs } from 'isard';
import { Control, IsardMap, Layer, useMap } from 'isard/react';
import { CoordinatesControl, SearchControl } from 'isard/ui';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, POSITION } from '../../shared/mgrs.ts';
import { element } from '../../shared/page.ts';

/** The MGRS grid over the map around while mounted */
const MgrsGrid = () => {
  const map = useMap();

  useEffect(() => {
    const grid = map?.addMgrsGrid();

    return () => grid?.remove();
  }, [map]);

  return null;
};

const SEARCH = new SearchControl();
const COORDINATES = new CoordinatesControl({ crs: 'MGRS' });
// A position given in MGRS: the middle of the metre it names, written back to 100 m
const { lonLat } = fromMgrs(POSITION);
const PLACE = [{ type: 'Feature' as const, geometry: { type: 'Point' as const, coordinates: lonLat }, properties: {} }];
const LABEL = () => toMgrs(lonLat, 3);
const OFFSET: [number, number] = [0.8, 0];

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} projection="mercator" basemap="ign-plan">
      <MgrsGrid />
      <Control control={SEARCH} position="top-right" />
      <Control control={COORDINATES} position="bottom-left" />
      {/* A glow around it, fading from its center to its edge (`blur`: 1, MapLibre's `circle-blur`) */}
      <Layer type="circles" data={PLACE} color="rgba(192, 57, 43, 0.45)" radius={22} blur={1} />
      <Layer type="circles" data={PLACE} color="#c0392b" radius={6} strokeColor="#fff" strokeWidth={2} />
      <Layer
        type="symbols"
        data={PLACE}
        text={LABEL}
        size={13}
        color="#c0392b"
        haloColor="#fff"
        haloWidth={2}
        anchor="left"
        offset={OFFSET}
      />
    </IsardMap>
    <div className="panel">
      <h1>Positions in MGRS</h1>
      <p>
        The MGRS grid: its 100 km squares named, then its 10 km and 1 km lines as you zoom in. The pointer's position in
        MGRS at the bottom (a click copies it); type one in the search box, <code>{POSITION}</code>, to go there.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
