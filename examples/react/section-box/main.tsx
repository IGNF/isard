/**
 * A section box in React: buildingSMART's sample building (its architecture, its structure, its ventilation; IFC files
 * read in the page by `loadIfc`, placed by their own georeferencing) cut by a `<ClipBox>`. What lies inside the box is
 * cut, all around it stays, or what lies outside it, as a BIM viewer's section box; the walls' sections filled. Its handles size and move it, the
 * box kept in a state (`onChange`); a slider turns it. Standing inside (`setFirstPerson`), the eye looks all around, up
 * to the sky; the garden and the terrain around it are the ground.
 */
import { type ClipBox as Box, type IfcPlace, loadIfc, type ModelInstance } from 'isard';
import { ClipBox, IsardMap, Layer, useMap, useMapEvent } from 'isard/react';
import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES =
  'https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/';
/** The building's files, and its garden and the terrain around it: the ground it stands on */
const DISCIPLINES = [
  'Building-Architecture',
  'Building-Structural',
  'Building-Hvac',
  'Building-Landscaping',
  'Infra-Landscaping',
];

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

/** The box at first: over the building, along its walls, from 1.5 m above its floor (3.55 m under its georeferenced
 * origin) to over its roof: a plan's cut */
const boxAt = (place: IfcPlace): Box => ({
  position: place.lonLat,
  altitude: place.elevation - 2.05,
  altitudeReference: 'sea',
  size: [16, 20, 6],
  heading: place.heading,
  cut: 'inside',
  handles: true,
});

/** Standing inside: while `picking`, a click puts the eye there, `height` metres up, a drag turning it all around, up to
 * the sky; `standing` false, back to turning around the map */
const Eye = ({
  picking,
  standing,
  height,
  onStood,
}: {
  picking: boolean;
  standing: boolean;
  height: number;
  onStood: () => void;
}) => {
  const map = useMap();

  useMapEvent('click', ({ lonLat }) => {
    if (!picking || !lonLat || !map) return;
    map.setFirstPerson({ lonLat, height, bearing: map.getCamera().bearing });
    onStood();
  });
  if (map?.firstPerson && !standing) map.setFirstPerson(undefined);

  return null;
};

const App = () => {
  const [files, setFiles] = useState<Meshed[]>([]);
  const [eye, setEye] = useState<'map' | 'picking' | 'standing'>('map');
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
  const cut = (side: 'inside' | 'outside') => {
    setBox((b) => b && { ...b, cut: side });
    setOn(true);
  };

  return (
    <>
      <IsardMap
        id="map"
        center={[179.0801, -8.46221]}
        zoom={21.2}
        pitch={55}
        bearing={20}
        maxPitch={85}
        basemap="osm-liberty"
      >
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
        <Eye
          picking={eye === 'picking'}
          standing={eye === 'standing'}
          // 1.6 m above the floor, 3.55 m under the georeferenced origin
          height={(files[0]?.place.elevation ?? 0) - 3.55 + 1.6}
          onStood={() => setEye('standing')}
        />
      </IsardMap>
      <div className="panel">
        <h1>A section box</h1>
        <p>
          buildingSMART's sample building (architecture, structure, ventilation) cut by a box: what lies inside it, all
          around it staying, or what lies outside it, as a BIM viewer's section box. The walls and slabs cut are filled.
          Drag a disc on a face to size the box, the one at its middle to move it. Stand inside to look all around, up
          to the sky.
        </p>
        <div className="buttons">
          <button type="button" className={on && box?.cut === 'inside' ? 'on' : ''} onClick={() => cut('inside')}>
            Cut inside
          </button>
          <button type="button" className={on && box?.cut === 'outside' ? 'on' : ''} onClick={() => cut('outside')}>
            Keep inside
          </button>
          <button type="button" className={on ? '' : 'on'} onClick={() => setOn(false)}>
            Off
          </button>
        </div>
        <label>
          Turn <input type="range" min={-90} max={90} value={turn} onChange={(e) => setTurn(Number(e.target.value))} />
        </label>
        <div className="buttons">
          <button type="button" onClick={() => setEye(eye === 'map' ? 'picking' : 'map')}>
            {{ map: 'Stand inside', picking: 'Click where to stand', standing: 'Back to the map' }[eye]}
          </button>
        </div>
        <p className="credit">{box?.size.map((m) => `${m.toFixed(1)} m`).join(' × ')}</p>
        <p className="credit">
          buildingSMART International, Certification datasets, CC BY 4.0. Read by web-ifc (ThatOpen, MPL-2.0).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
