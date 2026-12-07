/**
 * IFC models in React: two BIM models read from their IFC files in the page, each an `<Ifc>` (web-ifc in a worker,
 * each storey meshed when asked and shown as it comes, those above the storey chosen hidden: `upTo`); an element clicked (`pickFeature`: the element under the point) highlighted, its IFC attributes
 * and property sets shown.
 */
import type { IfcModel, IfcProperties, ModelInstance, ModelLayer } from 'isard';
import { Ifc, IsardMap, useMap, useMapEvent } from 'isard/react';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

/** The models: FZK-Haus where its file places it (its site), the Duplex 40 metres east of it */
const SITE: [number, number] = [8.436539, 49.100435];
const MODELS: { name: string; url: string; instance?: ModelInstance }[] = [
  { name: 'FZK-Haus', url: `${FILES}AC20-FZK-Haus.ifc` },
  {
    name: 'Duplex',
    url: `${FILES}duplex.ifc`,
    instance: { lonLat: [SITE[0] + 40 / (111320 * Math.cos((SITE[1] * Math.PI) / 180)), SITE[1]] },
  },
];

/** A model read: its name, its model */
interface Placed {
  name: string;
  model: IfcModel;
}

/** The element picked: its model, its index and its properties */
interface Picked {
  placed: Placed;
  index: number;
  properties: IfcProperties;
}

/** Each model an `<Ifc>`, its storeys shown up to `level`; a click picks an element, highlighted */
const Models = ({
  level,
  onRead,
  onPick,
}: {
  level: number;
  onRead: (placed: Placed) => void;
  onPick: (p: Picked) => void;
}) => {
  const map = useMap();
  const layers = useRef(new Map<ModelLayer, Placed>());
  const highlighted = useRef<ModelLayer>(undefined);

  useMapEvent('click', async ({ point }) => {
    const hit = await map?.pickFeature(point, { layers: [...layers.current.keys()] });
    const layer = hit?.layer as ModelLayer | undefined;
    const owner = layer && layers.current.get(layer);

    highlighted.current?.setHighlight(undefined);
    highlighted.current = layer;
    if (hit && layer && owner) {
      layer.setHighlight({ feature: hit.index });
      owner.model
        .properties(hit.index)
        .then((properties) => onPick({ placed: owner, index: hit.index, properties }))
        .catch(console.error);
    }
  });

  return MODELS.map(({ name, url, instance }) => (
    <Ifc
      key={name}
      url={url}
      altitudeReference="ground"
      upTo={level}
      onLoad={(model) => onRead({ name, model })}
      onLayer={(layer, _, model) => layers.current.set(layer, { name, model })}
      {...(instance && { instance })}
    />
  ));
};

const App = () => {
  const [placed, setPlaced] = useState<Placed[]>([]);
  const [level, setLevel] = useState(Number.POSITIVE_INFINITY);
  const [picked, setPicked] = useState<Picked>();
  const most = Math.max(0, ...placed.map((p) => p.model.storeys.length));

  const e = picked?.placed.model.elements[picked.index];

  return (
    <>
      <IsardMap id="map" center={[8.43678, 49.10038]} zoom={19.1} pitch={58} bearing={-20} basemap="osm-liberty">
        <Models level={level} onRead={(read) => setPlaced((list) => [...list, read])} onPick={setPicked} />
      </IsardMap>
      <div className="panel">
        <h1>IFC models</h1>
        <p>
          Two BIM models read from their IFC files in the page: the KIT's FZK-Haus at the site its file gives, in
          Karlsruhe, and buildingSMART's Duplex beside it. Show them up to a storey (from the lowest); click an element
          for its IFC properties.
        </p>
        <div className="buttons" id="storeys">
          {Array.from({ length: most }, (_, i) => (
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
        {placed.length === 0 && <p className="credit">Loading the models…</p>}
        {picked && e && (
          <>
            <p>
              <b>{e.type}</b> {e.name} · {picked.placed.name}, {picked.placed.model.storeys[e.storey]?.name}
            </p>
            <table>
              <tbody>
                {Object.entries(picked.properties).flatMap(([set, values]) => [
                  <tr key={set}>
                    <th colSpan={2}>{set}</th>
                  </tr>,
                  ...Object.entries(values).map(([name, value]) => (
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
