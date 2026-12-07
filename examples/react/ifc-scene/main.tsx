/**
 * A georeferenced BIM scene in React: buildingSMART's sample scene, one IFC file per discipline, each a
 * `<Layer type="models" format="ifc">` placed by its own georeferencing (`IfcMapConversion` in UTM zone 60 south), at
 * its height above the sea: the files fit together. A file's hidden without instances; an element clicked highlighted,
 * its IFC properties shown.
 */
import type { ModelLayer } from 'isard';
import { IsardMap, Layer, useMap, useMapEvent } from 'isard/react';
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

/** The element picked: its file's name and its feature's properties */
interface Picked {
  file: string;
  properties: Record<string, unknown>;
}

/** Each file a models `<Layer>`, placed by its own georeferencing, none of a hidden one drawn; once they are read, the
 * files told; a click picks an element, highlighted */
const Scene = ({
  hidden,
  onRead,
  onPick,
}: {
  hidden: Set<string>;
  onRead: (read: string[]) => void;
  onPick: (p: Picked) => void;
}) => {
  const map = useMap();
  const layers = useRef(new Map<ModelLayer, string>());
  const highlighted = useRef<ModelLayer>(undefined);

  // Once everything is loaded: the files whose layer has its place
  useMapEvent('idle', () => {
    onRead([...layers.current].filter(([layer]) => layer.getIfc()?.place).map(([, name]) => name));
  });
  useMapEvent('click', async ({ point }) => {
    const hit = await map?.pickFeature(point, { layers: [...layers.current.keys()] });
    const layer = hit?.layer as ModelLayer | undefined;
    const file = layer && layers.current.get(layer);

    highlighted.current?.setHighlight(undefined);
    highlighted.current = layer;
    if (hit?.feature && layer && file) {
      layer.setHighlight({ feature: hit.index });
      onPick({ file, properties: hit.feature.properties });
    }
  });

  return DISCIPLINES.map(([name]) => (
    <Layer
      key={name}
      type="models"
      url={`${FILES}${name}.ifc`}
      format="ifc"
      altitudeReference="sea"
      instances={hidden.has(name) ? [] : undefined}
      onLayer={(layer) => layers.current.set(layer, name)}
    />
  ));
};

const App = () => {
  const [files, setFiles] = useState<string[]>([]);
  const [hidden, setHidden] = useState(new Set<string>());
  const [picked, setPicked] = useState<Picked>();

  const toggle = (name: string) =>
    setHidden((set) => {
      const next = new Set(set);

      if (!next.delete(name)) next.add(name);

      return next;
    });
  const { class: type, name, storey: _storey, ...sets } = picked?.properties ?? {};

  return (
    <>
      <IsardMap id="map" center={[179.08008, -8.46228]} zoom={18.4} pitch={60} bearing={30} basemap="osm-liberty">
        <Scene hidden={hidden} onRead={setFiles} onPick={setPicked} />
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
              disabled={!files.includes(name)}
              onClick={() => toggle(name)}
            >
              {label}
            </button>
          ))}
        </div>
        {picked ? (
          <>
            <p>
              <b>{String(type)}</b> {String(name)} · {picked.file}
            </p>
            <table>
              <tbody>
                {Object.entries(sets).flatMap(([set, values]) => [
                  <tr key={set}>
                    <th colSpan={2}>{set}</th>
                  </tr>,
                  ...Object.entries(values as Record<string, unknown>).map(([key, value]) => (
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
