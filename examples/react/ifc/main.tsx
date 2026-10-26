/**
 * IFC models in React: two BIM models read from their IFC files in the page (`loadIfc` of `isard/formats`: web-ifc in
 * a worker, each storey a glTF binary, each element a feature), each storey a models `<Layer>` (its instances none
 * when above the storey chosen); an element clicked (`pickFeature`: the element under the point) gives its IFC
 * attributes and property sets.
 */
import { type IfcModel, type IfcProperties, loadIfc, type ModelLayer } from 'isard';
import { IsardMap, Layer, useMap, useMapEvent } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

/** A model where it stands */
interface Placed {
  name: string;
  model: IfcModel;
  lonLat: [number, number];
}

/** The element picked: its model, its index and its properties */
interface Picked {
  placed: Placed;
  index: number;
  properties: IfcProperties;
}

/** The models read once, FZK-Haus at its site and the Duplex 40 metres east of it */
const read = async (): Promise<Placed[]> => {
  const [haus, duplex] = await Promise.all([loadIfc(`${FILES}AC20-FZK-Haus.ifc`), loadIfc(`${FILES}duplex.ifc`)]);
  const site = haus.site?.lonLat ?? [8.43685, 49.10045];
  const east = 40 / (111320 * Math.cos((site[1] * Math.PI) / 180));

  return [
    { name: 'FZK-Haus', model: haus, lonLat: site },
    { name: 'Duplex', model: duplex, lonLat: [site[0] + east, site[1]] },
  ];
};

/** The storeys of the models as layers, those above `level` without instances; a click picks an element */
const Models = ({ placed, level, onPick }: { placed: Placed[]; level: number; onPick: (p: Picked) => void }) => {
  const map = useMap();
  const layers = useRef(new Map<ModelLayer, Placed>());

  useMapEvent('click', ({ point }) => {
    const hit = map?.pickFeature(point, { layers: [...layers.current.keys()] });
    const owner = hit && layers.current.get(hit.layer as ModelLayer);

    if (hit && owner) {
      owner.model
        .properties(hit.index)
        .then((properties) => onPick({ placed: owner, index: hit.index, properties }))
        .catch(console.error);
    }
  });

  return placed.flatMap((p) =>
    p.model.storeys.map((storey, i) => (
      <Layer
        key={`${p.name}-${storey.id}`}
        type="models"
        data={storey.data}
        instances={i <= level ? [{ lonLat: p.lonLat }] : []}
        onLayer={(layer) => layers.current.set(layer, p)}
      />
    )),
  );
};

const App = () => {
  const [placed, setPlaced] = useState<Placed[]>([]);
  const [level, setLevel] = useState(Number.POSITIVE_INFINITY);
  const [picked, setPicked] = useState<Picked>();
  const most = Math.max(0, ...placed.map((p) => p.model.storeys.length));

  useEffect(() => {
    const reading = read();

    reading.then(setPlaced).catch(console.error);

    return () => {
      reading
        .then((list) => {
          list.forEach((p) => {
            p.model.close();
          });
        })
        .catch(() => undefined);
    };
  }, []);

  const e = picked?.placed.model.elements[picked.index];

  return (
    <>
      <IsardMap id="map" center={[8.43664, 49.10036]} zoom={19.1} pitch={58} bearing={-20} basemap="osm-liberty">
        <Models placed={placed} level={level} onPick={setPicked} />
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
