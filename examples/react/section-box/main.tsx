/**
 * A section box in React: buildingSMART's sample building (its architecture, its structure, its ventilation; IFC files
 * read in the page by `loadIfc`, placed by their own georeferencing) cut by a `<ClipBox>`. Outside the box everything
 * is cut, as in a BIM viewer, or inside it, a cutaway; the walls' sections filled. Its handles size and move it, the
 * box kept in a state (`onChange`); a slider turns it.
 */
import { type ClipBox as Box, type IfcPlace, loadIfc, type ModelInstance } from 'isard';
import { ClipBox, IsardMap, Layer } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES =
  'https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/';
const DISCIPLINES = ['Building-Architecture', 'Building-Structural', 'Building-Hvac'];

/** A file's storeys meshed, where they stand */
interface Meshed {
  storeys: Uint8Array<ArrayBuffer>[];
  instance: ModelInstance;
  place: IfcPlace;
}

/** A file read, placed by its map conversion, its storeys meshed (none without a conversion) */
const read = async (name: string): Promise<Meshed | undefined> => {
  const model = await loadIfc(`${FILES}${name}.ifc`);
  const place = model.place;

  if (!place) return undefined;

  const storeys = await Promise.all(model.storeys.map((storey) => storey.load()));

  return { storeys, instance: { lonLat: place.lonLat, heading: place.heading, altitude: place.elevation }, place };
};

/** The box at first: around the building, along its walls, from under its floor (3.55 m under its georeferenced
 * origin) up to 1.5 m above it, a plan's cut */
const boxAt = (place: IfcPlace): Box => ({
  position: place.lonLat,
  altitude: place.elevation - 3.8,
  altitudeReference: 'sea',
  size: [16, 20, 1.75],
  heading: place.heading,
  cut: 'outside',
  handles: true,
});

const App = () => {
  const [files, setFiles] = useState<Meshed[]>([]);
  const [box, setBox] = useState<Box>();
  const [on, setOn] = useState(true);
  const [turn, setTurn] = useState(0);

  useEffect(() => {
    Promise.all(DISCIPLINES.map(read))
      .then((read) => {
        const meshed = read.filter((m) => m !== undefined);
        const [first] = meshed;

        setFiles(meshed);
        if (first) setBox(boxAt(first.place));
      })
      .catch(console.error);
  }, []);

  const heading = (files[0]?.place.heading ?? 0) + turn;
  const cut = (side: 'outside' | 'inside') => {
    setBox((b) => b && { ...b, cut: side });
    setOn(true);
  };

  return (
    <>
      <IsardMap id="map" center={[179.0801, -8.46221]} zoom={21.2} pitch={55} bearing={20} basemap="osm-liberty">
        {files.flatMap((file, f) =>
          file.storeys.map((data, s) => (
            <Layer
              // biome-ignore lint/suspicious/noArrayIndexKey: the files and storeys keep their order
              key={`${f}-${s}`}
              type="models"
              data={data}
              instances={[file.instance]}
              altitudeReference="sea"
            />
          )),
        )}
        {on && box && <ClipBox {...box} heading={heading} onChange={(moved) => setBox(moved)} />}
      </IsardMap>
      <div className="panel">
        <h1>A section box</h1>
        <p>
          buildingSMART's sample building (architecture, structure, ventilation) cut by a box: what lies outside it, as
          in a BIM viewer, or inside it, a cutaway. The walls and slabs cut are filled. Drag a disc on a face to size
          the box, the one under its foot to move it.
        </p>
        <div className="buttons">
          <button type="button" className={on && box?.cut === 'outside' ? 'on' : ''} onClick={() => cut('outside')}>
            Keep inside
          </button>
          <button type="button" className={on && box?.cut === 'inside' ? 'on' : ''} onClick={() => cut('inside')}>
            Cut inside
          </button>
          <button type="button" className={on ? '' : 'on'} onClick={() => setOn(false)}>
            Off
          </button>
        </div>
        <label>
          Turn <input type="range" min={-90} max={90} value={turn} onChange={(e) => setTurn(Number(e.target.value))} />
        </label>
        <p className="credit">{box?.size.map((m) => `${m.toFixed(1)} m`).join(' × ')}</p>
        <p className="credit">
          buildingSMART International, Certification datasets, CC BY 4.0. Read by web-ifc (ThatOpen, MPL-2.0).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
