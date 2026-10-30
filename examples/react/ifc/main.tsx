/**
 * IFC models in React: two BIM models read from their IFC files in the page (`loadIfc` of `isard/formats`: web-ifc in
 * a worker, each storey meshed when asked), each storey a models `<Layer>` as it comes (its instances none when above
 * the storey chosen); an element clicked (`pickFeature`: the element under the point) highlighted, its IFC attributes
 * and property sets shown.
 */
import { type IfcModel, type IfcProperties, loadIfc, type ModelInstance, type ModelLayer } from 'isard';
import { IsardMap, Layer, useMap, useMapEvent } from 'isard/react';
import { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

/** A model where it stands */
interface Placed {
  name: string;
  model: IfcModel;
  instance: ModelInstance;
}

/** The element picked: its model, its index and its properties */
interface Picked {
  placed: Placed;
  index: number;
  properties: IfcProperties;
}

/** The models opened once: FZK-Haus where its file places it, the Duplex 40 metres east of it */
const read = async (): Promise<Placed[]> => {
  const [haus, duplex] = await Promise.all([loadIfc(`${FILES}AC20-FZK-Haus.ifc`), loadIfc(`${FILES}duplex.ifc`)]);
  const place = haus.place ?? { lonLat: [8.43685, 49.10045] as [number, number], heading: 0 };
  const east = 40 / (111320 * Math.cos((place.lonLat[1] * Math.PI) / 180));

  return [
    { name: 'FZK-Haus', model: haus, instance: { lonLat: place.lonLat, heading: place.heading } },
    { name: 'Duplex', model: duplex, instance: { lonLat: [place.lonLat[0] + east, place.lonLat[1]] } },
  ];
};

/** A model's storeys meshed one after the other from the lowest, each a layer as it comes (`onLayer`); those above
 * `level` without instances */
const Storeys = ({
  placed,
  level,
  onLayer,
}: {
  placed: Placed;
  level: number;
  onLayer: (layer: ModelLayer, placed: Placed) => void;
}) => {
  const [meshed, setMeshed] = useState<Uint8Array<ArrayBuffer>[]>([]);

  useEffect(() => {
    const state = { gone: false };

    (async () => {
      for (const storey of placed.model.storeys) {
        const data = await storey.load();

        if (state.gone) return;
        setMeshed((list) => [...list, data]);
      }
    })().catch(console.error);

    return () => {
      state.gone = true;
    };
  }, [placed]);

  return meshed.map((data, i) => (
    <Layer
      key={placed.model.storeys[i]?.id}
      type="models"
      data={data}
      instances={i <= level ? [placed.instance] : []}
      onLayer={(layer) => onLayer(layer, placed)}
    />
  ));
};

/** The models' storeys; a click picks an element, highlighted */
const Models = ({ placed, level, onPick }: { placed: Placed[]; level: number; onPick: (p: Picked) => void }) => {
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
      layer.setHighlight(hit.index);
      owner.model
        .properties(hit.index)
        .then((properties) => onPick({ placed: owner, index: hit.index, properties }))
        .catch(console.error);
    }
  });

  return placed.map((p) => (
    <Storeys key={p.name} placed={p} level={level} onLayer={(layer, owner) => layers.current.set(layer, owner)} />
  ));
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
      <IsardMap id="map" center={[8.43678, 49.10038]} zoom={19.1} pitch={58} bearing={-20} basemap="osm-liberty">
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
