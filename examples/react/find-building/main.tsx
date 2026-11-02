/**
 * Find a building in React: an address typed, its places from the Géoplateforme's completion (`useLoaded`, each text
 * a key: the last one asked only), the building at the place chosen found in the BD TOPO, framed from its ground to
 * its roof (`fitBounds`), the tiles of Bâtiments 3D over it loaded to their finest level (`refine` on the layer's
 * handle, from `onLayer`), the building found in them by its BD TOPO id (`find`) and colored (`featureColor`, kept the
 * same function from one render to the next: `useMemo`).
 */
import { batiments3d, type GeocodedPlace, type GeoMap, geoplateformeGeocode, type Tiles3dLayer } from 'isard';
import { IsardMap, Layer, useLoaded } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { HIGHLIGHT } from '../../shared/buildings.ts';
import { buildingAt } from '../../shared/find-building.ts';
import { element } from '../../shared/page.ts';

/** The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes */
const IGN_RELIEF = { model: 'ign' } as const;

const BUILDINGS = batiments3d({ color: '#d0d0d0' });

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [layer, setLayer] = useState<Tiles3dLayer>();
  const [text, setText] = useState('');
  const [chosen, setChosen] = useState<string>();
  const [status, setStatus] = useState<string>();
  const places = useLoaded(text.trim().length >= 3 ? `places:${text}` : undefined, (signal) =>
    geoplateformeGeocode(text, { count: 6, signal }),
  );
  const featureColor = useMemo(
    () =>
      chosen
        ? (properties: Record<string, unknown>) => (properties.cleabs === chosen ? HIGHLIGHT : undefined)
        : undefined,
    [chosen],
  );

  /** Frames the building at a place, loads its tiles to their finest level, then finds and colors it */
  const show = async ({ label, lonLat }: GeocodedPlace) => {
    if (!map || !layer) return;
    setText(label);
    setStatus('Looking for the building…');

    const building = await buildingAt(lonLat, (at) => map.geoidHeight(at));

    if (!building) {
      setStatus('No building of the BD TOPO there.');

      return;
    }

    const about = `${building.use}, ${building.height.toFixed(0)} m`;

    setStatus(`${about}: loading its tiles…`);
    map.fitBounds(building.box, { pitch: 55, padding: 80, fly: true });
    await layer.refine(building.box);
    setChosen(building.cleabs);
    setStatus(
      `${about}: ${layer.find((properties) => properties.cleabs === building.cleabs) ? 'found' : 'not'} in Bâtiments 3D.`,
    );
  };

  return (
    <>
      <IsardMap
        id="map"
        center={[2.3317, 48.8708]}
        zoom={15.6}
        pitch={50}
        bearing={-20}
        basemap="ign-plan"
        terrain={IGN_RELIEF}
        onLoad={setMap}
      >
        <Layer type="tiles3d" {...BUILDINGS} featureColor={featureColor} onLayer={setLayer} />
      </IsardMap>
      <div className="panel">
        <h1>Find a building</h1>
        <p>
          Type an address in France: the map frames the building there, loads its tiles of Bâtiments 3D to their finest
          level and finds it in them.
        </p>
        <p>
          <input
            type="search"
            value={text}
            placeholder="12 rue de la Paix, Paris"
            autoComplete="off"
            onChange={(event) => setText(event.target.value)}
          />
        </p>
        <ul className="places">
          {(places ?? [])
            .filter((place) => place.label !== text)
            .map((place) => (
              <li key={place.label}>
                <button type="button" onClick={() => show(place).catch((error: unknown) => setStatus(String(error)))}>
                  {place.label}
                </button>
              </li>
            ))}
        </ul>
        <p className="note">{status}</p>
        <p className="note">Bâtiments 3D is a beta of the IGN, shown here to test implementations.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
