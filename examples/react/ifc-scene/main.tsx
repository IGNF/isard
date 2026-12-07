/**
 * A georeferenced BIM scene in React: buildingSMART's sample scene, one IFC file per discipline, each read in the page
 * (`loadIfc` of `isard/formats`) and placed by its own georeferencing (`IfcMapConversion` in UTM zone 60 south:
 * `model.place`), at its height above the sea: the files fit together. Each storey a models `<Layer>` as it is
 * meshed, a file's hidden without instances; an element clicked highlighted, its IFC properties shown.
 */
import type { IfcModel, IfcProperties, ModelLayer } from 'isard';
import { Ifc, IsardMap, useMap, useMapEvent } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES =
  'https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/';

/** The files of the scene and their buttons' labels */
const DISCIPLINES: [file: string, label: string][] = [
  ['Building-Architecture', 'Architecture'],
  ['Building-Structural', 'Structure'],
  ['Building-Hvac', 'HVAC'],
  ['Building-Landscaping', 'Garden'],
  ['Infra-Landscaping', 'Terrain'],
  ['Infra-Bridge', 'Bridge'],
  ['Infra-Road', 'Road'],
  ['Infra-Rail', 'Railway'],
  ['Infra-Plumbing', 'Plumbing'],
  ['Infra-Electrical', 'Electrical'],
];

/** A file read: its name, its model */
interface File {
  name: string;
  model: IfcModel;
}

/** The element picked: its file, its index and its properties */
interface Picked {
  file: File;
  index: number;
  properties: IfcProperties;
}

/** Each file an `<Ifc>`, placed by its own georeferencing, its storeys shown as they are meshed (none of a hidden one);
 * a click picks an element, highlighted */
const Scene = ({
  hidden,
  onRead,
  onPick,
}: {
  hidden: Set<string>;
  onRead: (file: File) => void;
  onPick: (p: Picked) => void;
}) => {
  const map = useMap();
  // The storeys' layers and their files, the elements picked among
  const layers = useRef(new Map<ModelLayer, File>());
  const highlighted = useRef<ModelLayer>(undefined);

  useMapEvent('click', async ({ point }) => {
    const hit = await map?.pickFeature(point, { layers: [...layers.current.keys()] });
    const layer = hit?.layer as ModelLayer | undefined;
    const file = layer && layers.current.get(layer);

    highlighted.current?.setHighlight(undefined);
    highlighted.current = layer;
    if (hit && layer && file) {
      layer.setHighlight({ feature: hit.index });
      file.model
        .properties(hit.index)
        .then((properties) => onPick({ file, index: hit.index, properties }))
        .catch(console.error);
    }
  });

  return DISCIPLINES.map(([name]) => (
    <Ifc
      key={name}
      url={`${FILES}${name}.ifc`}
      hidden={hidden.has(name)}
      onLoad={(model) => onRead({ name, model })}
      onLayer={(layer, _, model) => layers.current.set(layer, { name, model })}
    />
  ));
};

const App = () => {
  const [files, setFiles] = useState<File[]>([]);
  const [hidden, setHidden] = useState(new Set<string>());
  const [picked, setPicked] = useState<Picked>();

  const toggle = (name: string) =>
    setHidden((set) => {
      const next = new Set(set);

      if (!next.delete(name)) next.add(name);

      return next;
    });
  const e = picked?.file.model.elements[picked.index];

  return (
    <>
      <IsardMap id="map" center={[179.08008, -8.46228]} zoom={18.4} pitch={60} bearing={30} basemap="osm-liberty">
        <Scene hidden={hidden} onRead={(file) => setFiles((list) => [...list, file])} onPick={setPicked} />
      </IsardMap>
      <div className="panel">
        <h1>A georeferenced BIM scene</h1>
        <p>
          buildingSMART's sample scene, one IFC file per discipline (architecture, structure, HVAC, landscaping, a
          bridge, a road, a railway, plumbing, electrical), each placed on the map by its own georeferencing (
          <code>IfcMapConversion</code> in UTM 60S): they fit together. Show or hide each; click an element for its IFC
          properties.
        </p>
        <div className="buttons" id="files">
          {DISCIPLINES.map(([name, label]) => (
            <button
              key={name}
              type="button"
              className={hidden.has(name) ? '' : 'on'}
              disabled={!files.some((f) => f.name === name)}
              onClick={() => toggle(name)}
            >
              {label}
            </button>
          ))}
        </div>
        {picked && e ? (
          <>
            <p>
              <b>{e.type}</b> {e.name} · {picked.file.name}
            </p>
            <table>
              <tbody>
                {Object.entries(picked.properties).flatMap(([set, values]) => [
                  <tr key={set}>
                    <th colSpan={2}>{set}</th>
                  </tr>,
                  ...Object.entries(values).map(([key, value]) => (
                    <tr key={`${set}-${key}`}>
                      <td>{key}</td>
                      <td>{String(value)}</td>
                    </tr>
                  )),
                ])}
              </tbody>
            </table>
          </>
        ) : (
          <p className="credit">{files.length < DISCIPLINES.length ? 'Loading the models…' : 'Click an element.'}</p>
        )}
        <p className="credit">
          buildingSMART International, Certification datasets, CC BY 4.0. Read by web-ifc (ThatOpen, MPL-2.0).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
