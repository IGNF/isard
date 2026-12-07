/**
 * IFC models in React: two BIM models read from their IFC files by the models layer, each a
 * `<Layer type="models" format="ifc">` (web-ifc in a worker, the storeys, properties and place read by isard; those
 * above the storey chosen hidden: `storeys`); an element clicked (`pickFeature`: the element under the point)
 * highlighted, its IFC attributes and property sets shown.
 */
import type { IfcStorey, ModelInstance, ModelLayer } from 'isard';
import { IsardMap, Layer, useMap, useMapEvent } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

/** The models: FZK-Haus where its file places it (no instance), the Duplex 40 metres east of it */
const SITE: [number, number] = [8.436539, 49.100435];
const MODELS: { name: string; url: string; instances?: ModelInstance[] }[] = [
  { name: 'FZK-Haus', url: `${FILES}AC20-FZK-Haus.ifc` },
  {
    name: 'Duplex',
    url: `${FILES}duplex.ifc`,
    instances: [{ lonLat: [SITE[0] + 40 / (111320 * Math.cos((SITE[1] * Math.PI) / 180)), SITE[1]] }],
  },
];

/** The element picked: its model's name, its storeys and its feature's properties */
interface Picked {
  name: string;
  storeys: IfcStorey[];
  properties: Record<string, unknown>;
}

/** Each model a models `<Layer>`, its storeys shown up to `level`; once they are read, their storeys told; a click
 * picks an element, highlighted */
const Models = ({
  level,
  onRead,
  onPick,
}: {
  level: number;
  onRead: (storeys: IfcStorey[]) => void;
  onPick: (p: Picked) => void;
}) => {
  const map = useMap();
  const layers = useRef(new Map<ModelLayer, string>());
  const highlighted = useRef<ModelLayer>(undefined);

  // Once everything is loaded: the most storeys a model has
  useMapEvent('idle', () => {
    const read = [...layers.current.keys()].map((layer) => layer.getIfc()?.storeys ?? []);

    if (read.length === MODELS.length)
      onRead(read.reduce((most, storeys) => (storeys.length > most.length ? storeys : most)));
  });
  useMapEvent('click', async ({ point }) => {
    const hit = await map?.pickFeature(point, { layers: [...layers.current.keys()] });
    const layer = hit?.layer as ModelLayer | undefined;
    const name = layer && layers.current.get(layer);

    highlighted.current?.setHighlight(undefined);
    highlighted.current = layer;
    if (hit?.feature && layer && name) {
      layer.setHighlight({ feature: hit.index });
      onPick({ name, storeys: layer.getIfc()?.storeys ?? [], properties: hit.feature.properties });
    }
  });

  return MODELS.map(({ name, url, instances }) => (
    <Layer
      key={name}
      type="models"
      url={url}
      format="ifc"
      storeys={Number.isFinite(level) ? level : undefined}
      onLayer={(layer) => layers.current.set(layer, name)}
      {...(instances && { instances })}
    />
  ));
};

const App = () => {
  const [storeys, setStoreys] = useState<IfcStorey[]>([]);
  const [level, setLevel] = useState(Number.POSITIVE_INFINITY);
  const [picked, setPicked] = useState<Picked>();
  const { class: type, name, storey, ...sets } = picked?.properties ?? {};

  return (
    <>
      <IsardMap id="map" center={[8.43678, 49.10038]} zoom={19.1} pitch={58} bearing={-20} basemap="osm-liberty">
        <Models level={level} onRead={setStoreys} onPick={setPicked} />
      </IsardMap>
      <div className="panel">
        <h1>IFC models</h1>
        <p>
          Two BIM models read from their IFC files by the models layer: the KIT's FZK-Haus at the site its file gives,
          in Karlsruhe, and buildingSMART's Duplex beside it. Show them up to a storey (from the lowest); click an
          element for its IFC properties.
        </p>
        <div className="buttons" id="storeys">
          {Array.from({ length: storeys.length }, (_, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: the storeys' levels, fixed
            <button key={i} type="button" className={level === i ? 'on' : ''} onClick={() => setLevel(i)}>
              ≤ {i + 1}
            </button>
          ))}
          <button
            type="button"
            className={level === Number.POSITIVE_INFINITY ? 'on' : ''}
            onClick={() => setLevel(Number.POSITIVE_INFINITY)}
          >
            All
          </button>
        </div>
        {storeys.length === 0 && <p className="credit">Loading the models…</p>}
        {picked && (
          <>
            <p>
              <b>{String(type)}</b> {String(name)} · {picked.name}, {picked.storeys[Number(storey)]?.name}
            </p>
            <table>
              <tbody>
                {Object.entries(sets).flatMap(([set, values]) => [
                  <tr key={set}>
                    <th colSpan={2}>{set}</th>
                  </tr>,
                  ...Object.entries(values as Record<string, unknown>).map(([name, value]) => (
                    <tr key={`${set}-${name}`}>
                      <td>{name}</td>
                      <td>{String(value)}</td>
                    </tr>
                  )),
                ])}
              </tbody>
            </table>
          </>
        )}
        <p className="credit">
          FZK-Haus: IAI / Karlsruhe Institute of Technology. Duplex: buildingSMART, CC BY 4.0. Read by web-ifc
          (ThatOpen, MPL-2.0).
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
