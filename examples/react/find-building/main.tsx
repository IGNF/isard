/**
 * Find a building in React: the tallest buildings around the Opéra found by their attributes in the BD TOPO (a source
 * needing the map: `useSource`, the geoid's height from it), listed in a table. A double click on one frames it from its
 * ground to its roof (`fitBounds`), loads the tiles of Bâtiments 3D over it to their finest level (`refine` on the
 * layer's handle, from `onLayer`), finds it there by its BD TOPO id (`find`) and colors it (`featureColor`, kept the
 * same function from one render to the next: `useMemo`).
 */
import { batiments3d, type GeoMap, type Tiles3dLayer } from 'isard';
import { IsardMap, Layer, type Source, useSource } from 'isard/react';
import { useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { type Building, tallest } from '../../shared/find-building.ts';
import { element } from '../../shared/page.ts';
import { HIGHLIGHT } from '../../shared/tallest.ts';

/** The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes */
const IGN_RELIEF = { model: 'ign' } as const;

const BUILDINGS = batiments3d({ color: '#d0d0d0' });

/** The twelve tallest buildings, their boxes raised by the geoid the map knows */
const TALLEST: Source<Building[]> = {
  $source: 'tallest',
  map: true,
  load: async (_, map) => (map ? tallest(12, (lonLat) => map.geoidHeight(lonLat)) : []),
};

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  const [layer, setLayer] = useState<Tiles3dLayer>();
  const [chosen, setChosen] = useState<string>();
  const [status, setStatus] = useState<string>();
  const found = useSource(TALLEST, { map, onError: (error) => setStatus(String(error)) });
  const featureColor = useMemo(
    () =>
      chosen
        ? (properties: Record<string, unknown>) => (properties.cleabs === chosen ? HIGHLIGHT : undefined)
        : undefined,
    [chosen],
  );

  /** Frames a building, loads its tiles to their finest level, then finds and colors it */
  const show = async ({ cleabs, box }: Building) => {
    if (!map || !layer) return;
    setStatus('Loading its tiles…');
    map.fitBounds(box, { pitch: 55, padding: 80, fly: true });
    await layer.refine(box);
    setChosen(cleabs);
    setStatus(
      layer.find((properties) => properties.cleabs === cleabs) ? 'Found in Bâtiments 3D.' : 'Not in Bâtiments 3D.',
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
          The tallest buildings around the Opéra, from the BD TOPO. Double click one: the map frames it, loads its tiles
          to their finest level and finds it in Bâtiments 3D.
        </p>
        <table>
          <tbody>
            {(found ?? []).map((building) => (
              <tr
                key={building.cleabs}
                title={building.cleabs}
                onDoubleClick={() => {
                  show(building).catch((error: unknown) => setStatus(String(error)));
                }}
              >
                <td>{building.use}</td>
                <td>{building.height.toFixed(0)} m</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="note">
          {status ?? (found ? `${found.length} buildings: double click one.` : 'Loading the BD TOPO…')}
        </p>
        <p className="note">Bâtiments 3D is a beta of the IGN, shown here to test implementations.</p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
