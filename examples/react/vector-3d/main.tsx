/**
 * A 3D vector map in React: Paris drawn from OpenFreeMap's Liberty style entirely as geometry (`<Geometry>`: its
 * fills, lines and raised buildings), the trees of its parks, its street lamps and furniture, its labels, all from one `<VectorTiles>`; a summer
 * evening's sun and its shadows (`sun`). A click picks a feature and names its style layer.
 */
import { type LonLat, OPENFREEMAP_STYLES, type VectorLayer } from 'isard';
import { Furniture, Geometry, IsardMap, Labels, Lamps, Trees, useMap, useMapEvent, VectorTiles } from 'isard/react';
import { Popup } from 'isard/ui/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

/** A feature's name, else its height (a building's) */
const describe = ({ name, render_height: height }: Record<string, unknown>): string => {
  if (typeof name === 'string') return name;

  return typeof height === 'number' ? `${height} m high` : '';
};

/** The city as geometry, a click naming what is under it */
const City = () => {
  const map = useMap();
  const city = useRef<VectorLayer>(undefined);
  const [told, setTold] = useState<{ lonLat: LonLat; text: string }>();

  useMapEvent('click', async ({ point, lonLat }) => {
    const feature = city.current && (await map?.pickFeature(point, { layers: [city.current] }))?.feature;

    if (!lonLat || !feature || !('layer' in feature)) {
      setTold(undefined);

      return;
    }

    const what = describe(feature.properties ?? {});

    setTold({ lonLat, text: `${feature.layer}${what ? `: ${what}` : ''}` });
  });

  return (
    <>
      <Geometry ref={city} />
      {told && (
        <Popup lonLat={told.lonLat} onClose={() => setTold(undefined)}>
          {told.text}
        </Popup>
      )}
    </>
  );
};

/** A summer evening, the 21st of June at 19:15 in Paris: the sun low in the west, the shadows long toward the east */
const EVENING = { date: new Date('2026-06-21T17:15:00Z') };

const App = () => (
  <>
    <IsardMap id="map" center={[2.3376, 48.8606]} zoom={16.2} pitch={65} bearing={30} basemap="none" sun={EVENING}>
      <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
        <City />
        <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
        <Lamps />
        <Furniture />
        <Labels />
      </VectorTiles>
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
