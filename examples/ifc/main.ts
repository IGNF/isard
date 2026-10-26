/**
 * IFC models: two BIM models read from their IFC files in the page (`loadIfc` of `isard/formats`: web-ifc in a worker,
 * each storey a glTF binary, each element a feature): the KIT's FZK-Haus at the site its file gives (Karlsruhe), and
 * buildingSMART's Duplex beside it (its file puts it in Chicago). Storeys shown up to one; an element clicked
 * (`pickFeature`: the element under the point) gives its IFC attributes and property sets.
 */
import { GeoMap, type IfcModel, loadIfc, type ModelLayer } from 'isard';
import { element } from '../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

const map = await GeoMap.create(element('map'), {
  center: [8.43664, 49.10036],
  zoom: 19.1,
  pitch: 58,
  bearing: -20,
  basemap: 'osm-liberty',
});

/** A model and the layers of its storeys */
interface Shown {
  name: string;
  model: IfcModel;
  layers: ModelLayer[];
  lonLat: [number, number];
}

const [haus, duplex] = await Promise.all([loadIfc(`${FILES}AC20-FZK-Haus.ifc`), loadIfc(`${FILES}duplex.ifc`)]);
const site = haus.site?.lonLat ?? [8.43685, 49.10045];
const shown: Shown[] = [
  { name: 'FZK-Haus', model: haus, layers: [], lonLat: site },
  // Beside it, 40 metres east
  {
    name: 'Duplex',
    model: duplex,
    layers: [],
    lonLat: [site[0] + 40 / (111320 * Math.cos((site[1] * Math.PI) / 180)), site[1]],
  },
];

shown.forEach((s) => {
  s.layers = s.model.storeys.map((storey) => map.addModels({ data: storey.data, instances: [{ lonLat: s.lonLat }] }));
});

/** The storeys shown: up to the `level`-th from the lowest (each model's), all with `Infinity` */
const showUpTo = (level: number) => {
  shown.forEach((s) => {
    s.layers.forEach((layer, i) => {
      layer.setInstances(i <= level ? [{ lonLat: s.lonLat }] : []);
    });
  });
  element('storeys')
    .querySelectorAll('button')
    .forEach((b, i, all) => {
      b.className = (i === all.length - 1 ? Number.POSITIVE_INFINITY : i) === level ? 'on' : '';
    });
};

// A button per storey (the most a model has), and all
const most = Math.max(...shown.map((s) => s.model.storeys.length));
const button = (label: string, level: number) => {
  const b = document.createElement('button');

  b.textContent = label;
  b.addEventListener('click', () => showUpTo(level));

  return b;
};

element('storeys').replaceChildren(
  ...Array.from({ length: most }, (_, i) => button(`≤ ${i + 1}`, i)),
  button('All', Number.POSITIVE_INFINITY),
);
showUpTo(Number.POSITIVE_INFINITY);
element('element').innerHTML = '<p class="credit">Click an element.</p>';

/** An element's properties as a table: its type and name, then each set */
const describe = async (s: Shown, index: number) => {
  const target = element('element');
  const e = s.model.elements[index];

  if (!e) return;

  const properties = await s.model.properties(index);
  const table = document.createElement('table');
  const row = (cells: string[], header = false) => {
    const tr = table.insertRow();

    cells.forEach((c) => {
      const cell = document.createElement(header ? 'th' : 'td');

      cell.textContent = c;
      if (header) cell.colSpan = 2;
      tr.append(cell);
    });
  };
  const title = document.createElement('p');

  title.innerHTML = `<b>${e.type}</b> ${e.name} · ${s.name}, ${s.model.storeys[e.storey]?.name ?? ''}`;
  Object.entries(properties).forEach(([set, values]) => {
    row([set], true);
    Object.entries(values).forEach(([name, value]) => {
      row([name, String(value)]);
    });
  });
  target.replaceChildren(title, table);
};

map.on('click', ({ point }) => {
  const hit = map.pickFeature(point, { layers: shown.flatMap((s) => s.layers) });
  const s = hit && shown.find((m) => m.layers.includes(hit.layer as ModelLayer));

  if (hit && s) describe(s, hit.index).catch(console.error);
});
