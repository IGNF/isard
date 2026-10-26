/**
 * Bâtiments 3D in React: the IGN's buildings of France in 3D (a beta, `<Layer type="tiles3d">` of `batiments3d()`)
 * over the 3D vector map of OpenFreeMap's Liberty style without its raised buildings (`<VectorTiles>`: `<Geometry>`
 * of its other layers, its trees, street lamps, furniture and labels hidden behind the buildings). A building clicked
 * gives its BD TOPO attributes in a `<Popup>`; the night, a state, lights the streets and the lamps.
 */
import { batiments3d, type GeoMap, type LonLat, OPENFREEMAP_STYLES, type StyleLayer, type Tiles3dLayer } from 'isard';
import { Furniture, Geometry, IsardMap, Labels, Lamps, Layer, Popup, Trees, VectorTiles } from 'isard/react';
import { useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { buildingRows } from '../../shared/batiments-3d.ts';
import { element } from '../../shared/page.ts';

/** A summer evening at the Opéra, and the night after it */
const DAY = { date: new Date('2026-06-21T17:15:00Z') };
const NIGHT = { date: new Date('2026-06-21T21:30:00Z') };

/** The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes */
const IGN_RELIEF = { model: 'ign' } as const;

/** The ground, the streets, the water: the style's layers but its buildings */
const notBuildings = (l: StyleLayer) => l.type !== 'fill-extrusion';

/** The building clicked: where, its attributes */
interface Picked {
  lonLat: LonLat;
  properties: Record<string, unknown>;
}

const App = () => {
  const map = useRef<GeoMap>(undefined);
  const buildings = useRef<Tiles3dLayer>(undefined);
  const [night, setNight] = useState(false);
  const [picked, setPicked] = useState<Picked>();
  const tileset = useMemo(() => batiments3d({ color: '#ddd8cc' }), []);

  return (
    <>
      <IsardMap
        ref={map}
        id="map"
        center={[2.3322, 48.8705]}
        zoom={16.8}
        pitch={62}
        bearing={-20}
        basemap="none"
        terrain={IGN_RELIEF}
        sun={night ? NIGHT : DAY}
        onClick={({ point, lonLat }) => {
          const hit = buildings.current && map.current?.pickFeature(point, { layers: [buildings.current] });

          setPicked(hit?.feature && lonLat ? { lonLat, properties: hit.feature.properties ?? {} } : undefined);
        }}
      >
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry layers={notBuildings} />
          <Trees colors={{ crown: [0.2, 0.42, 0.12, 1] }} />
          <Lamps />
          <Furniture />
          {/* Behind the buildings of another layer than the tiles': hidden as told */}
          <Labels occluded />
        </VectorTiles>
        <Layer ref={buildings} type="tiles3d" {...tileset} />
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
