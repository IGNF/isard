/**
 * Bâtiments 3D in React: the IGN's buildings of France in 3D (a beta) in the 3D vector map of OpenFreeMap's Liberty
 * style, in place of its raised buildings where they have some (`<Geometry buildings3d={batiments3d()}>` in a
 * `<VectorTiles>`, its trees, street lamps, furniture and labels hidden behind the buildings). A building clicked
 * gives its BD TOPO attributes in a `<Popup>`; the night, a state, lights the streets and the lamps.
 */
import {
  batiments3d,
  type GeoMap,
  isStreet,
  type LonLat,
  OPENFREEMAP_STYLES,
  type StyleLayer,
  type VectorLayer,
} from 'isard';
import { Furniture, Geometry, IsardMap, Labels, Lamps, Trees, VectorTiles } from 'isard/react';
import { Popup } from 'isard/ui/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { buildingRows, publicLabels } from '../../shared/batiments-3d.ts';
import { element } from '../../shared/page.ts';

/** A summer noon at the Opéra (a blue sky, a white light), and the night */
const DAY = { date: new Date('2026-06-21T10:30:00Z') };
const NIGHT = { date: new Date('2026-06-21T21:30:00Z') };

/** The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes */
const IGN_RELIEF = { model: 'ign' } as const;

/** The buildings of Bâtiments 3D where it has some, a neutral grey, the style's elsewhere */
const BUILDINGS_3D = batiments3d({ color: '#d0d0d0' });

/** The ground, the streets, the water drawn into the relief's pages under the 3D buildings, the
 * style's buildings and streets alone as geometry (the streets glow at night) */
const ground = (l: StyleLayer) => l.type !== 'fill-extrusion';
const raised = (l: StyleLayer) => l.type === 'fill-extrusion' || isStreet(l);

/** The building clicked: where, its attributes */
interface Picked {
  lonLat: LonLat;
  properties: Record<string, unknown>;
}

const App = () => {
  const map = useRef<GeoMap>(undefined);
  const city = useRef<VectorLayer>(undefined);
  const [night, setNight] = useState(false);
  const [picked, setPicked] = useState<Picked>();

  return (
    <>
      <IsardMap
        ref={map}
        id="map"
        center={[2.3322, 48.8705]}
        zoom={16.8}
        pitch={62}
        maxPitch={85}
        bearing={-20}
        basemap="none"
        terrain={IGN_RELIEF}
        quality="auto"
        sun={night ? NIGHT : DAY}
        onClick={async ({ point, lonLat }) => {
          const buildings = city.current?.getBuildings3d();
          const hit = buildings && (await map.current?.pickFeature(point, { layers: [buildings] }));

          setPicked(hit?.feature && lonLat ? { lonLat, properties: hit.feature.properties ?? {} } : undefined);
        }}
      >
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry layers={ground} />
          <Geometry ref={city} layers={raised} buildings3d={BUILDINGS_3D} />
          <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
          <Lamps />
          <Furniture />
          {/* The streets, places and stations named, not the shops */}
          <Labels layers={publicLabels} />
        </VectorTiles>
        {picked && (
          <Popup lonLat={picked.lonLat} maxWidth="300px" closeOnClick={false} onClose={() => setPicked(undefined)}>
            <table>
              <tbody>
                {buildingRows(picked.properties).map(({ label, value, href }) => (
                  <tr key={label}>
                    <td>{label}</td>
                    <td>
                      {href ? (
                        <a href={href} target="_blank" rel="noreferrer">
                          {value}
                        </a>
                      ) : (
                        value
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Popup>
        )}
      </IsardMap>
      <div className="panel">
        <h1>Bâtiments 3D</h1>
        <p>
          The IGN's buildings of France in 3D, their roofs as they stand (BD TOPO and LiDAR HD), over the 3D vector map
          of Paris: its streets, trees, street lamps and labels. Click a building for its BD TOPO attributes.
        </p>
        <p>
          <button type="button" onClick={() => setNight(!night)}>
            {night ? 'Day' : 'Night'}
          </button>
        </p>
        <p className="note">Bâtiments 3D is a beta of the IGN, shown here to test implementations.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
