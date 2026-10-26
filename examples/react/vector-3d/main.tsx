/**
 * A 3D vector map in React: Paris drawn from OpenFreeMap's Liberty style entirely as geometry (`<VectorGeometry>`: its
 * fills, lines and raised buildings), a summer evening's sun and its shadows (`sun`), the trees of its parks and its
 * labels (a small component: they have no
 * component of their own). A click picks a feature and names its style layer.
 */
import { OPENFREEMAP_STYLES, Popup, type VectorLayer } from 'isard';
import { IsardMap, useMap, useMapEvent, VectorGeometry } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** A feature's name, else its height (a building's) */
const describe = ({ name, render_height: height }: Record<string, unknown>): string => {
  if (typeof name === 'string') return name;

  return typeof height === 'number' ? `${height} m high` : '';
};

/** The trees of the style's parks and woods, and its labels, once the map is there; freed when unmounted */
const TreesAndLabels = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return;

    const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    // Hidden by the buildings of the <VectorGeometry> (another tiles of the same style)
    tiles.labels({ occluded: true });

    return () => {
      tiles.destroy();
    };
  }, [map]);

  return null;
};

/** The city as geometry, a click naming what is under it */
const City = () => {
  const map = useMap();
  const city = useRef<VectorLayer>(undefined);
  const [popup] = useState(() => new Popup());

  useEffect(
    () => () => {
      popup.remove();
    },
    [popup],
  );
  useMapEvent('click', ({ point, lonLat }) => {
    const feature = city.current && map?.pickFeature(point, { layers: [city.current] })?.feature;

    if (!map || !lonLat || !feature || !('layer' in feature)) {
      popup.remove();

      return;
    }

    const what = describe(feature.properties ?? {});

    popup
      .setLonLat(lonLat)
      .setText(`${feature.layer}${what ? `: ${what}` : ''}`)
      .addTo(map);
  });

  return <VectorGeometry ref={city} style={OPENFREEMAP_STYLES.liberty} />;
};

/** A summer evening, the 21st of June at 19:15 in Paris: the sun low in the west, the shadows long toward the east */
const EVENING = { date: new Date('2026-06-21T17:15:00Z') };

const App = () => (
  <>
    <IsardMap id="map" center={[2.3376, 48.8606]} zoom={16.2} pitch={65} bearing={30} basemap="none" sun={EVENING}>
      <City />
      <TreesAndLabels />
    </IsardMap>
    <div className="panel">
      <h1>A 3D vector map</h1>
      <p>
        Paris from OpenFreeMap's Liberty style, all of it as geometry: the streets, the water, the buildings raised, the
        trees of the parks, their shadows, the labels. Turn and tilt the map; click a building, a road or a park.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
