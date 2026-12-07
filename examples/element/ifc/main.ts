/**
 * IFC models: two BIM models read from their IFC files in the page (`loadIfc` of `isard/formats`: web-ifc in a worker,
 * each storey meshed when asked, a glTF binary whose features are its elements): the KIT's FZK-Haus where its file
 * places it (its site in Karlsruhe, turned by its true north), and buildingSMART's Duplex beside it. Storeys meshed one
 * after the other and shown up to one; an element clicked (`pickFeature`: the element under the point) highlighted
 * (`setHighlight`), its IFC attributes and property sets shown.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { type IfcModel, loadIfc, type ModelInstance, type ModelLayer } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

defineIsardMap();

const map = await mapElement().ready;

/** A model, where it stands and the layers of its storeys (each made once its storey is meshed) */
interface Shown {
  name: string;
  model: IfcModel;
  instance: ModelInstance;
  layers: ModelLayer[];
}

const [haus, duplex] = await Promise.all([loadIfc(`${FILES}AC20-FZK-Haus.ifc`), loadIfc(`${FILES}duplex.ifc`)]);
// FZK-Haus where its file places it (its site, turned by its true north); the Duplex 40 metres east of it (its file
// puts it in Chicago)
const place = haus.place ?? { lonLat: [8.43685, 49.10045] as [number, number], heading: 0 };
const east = 40 / (111320 * Math.cos((place.lonLat[1] * Math.PI) / 180));
const shown: Shown[] = [
  { name: 'FZK-Haus', model: haus, instance: { lonLat: place.lonLat, heading: place.heading }, layers: [] },
  { name: 'Duplex', model: duplex, instance: { lonLat: [place.lonLat[0] + east, place.lonLat[1]] }, layers: [] },
];
/** The storey shown up to (all: `Infinity`) */
const shownUpTo = { level: Number.POSITIVE_INFINITY };

// Each model's storeys meshed one after the other from the lowest, each shown as it comes
shown.forEach(async (s) => {
  for (const [i, storey] of s.model.storeys.entries()) {
    const data = await storey.load();

    s.layers[i] = map.addModels({ data, instances: i <= shownUpTo.level ? [s.instance] : [] });
  }
});

/** The storeys shown: up to the `level`-th from the lowest (each model's), all with `Infinity` */
const showUpTo = (level: number) => {
  shownUpTo.level = level;
  shown.forEach((s) => {
    s.layers.forEach((layer, i) => {
      layer.setInstances(i <= level ? [s.instance] : []);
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

/** The layer whose element is highlighted */
const highlighted: { layer: ModelLayer | undefined } = { layer: undefined };

// An element clicked: highlighted, its properties shown
map.on('click', async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: shown.flatMap((s) => s.layers) });
  const layer = hit?.layer as ModelLayer | undefined;
  const s = layer && shown.find((m) => m.layers.includes(layer));

  highlighted.layer?.setHighlight(undefined);
  highlighted.layer = layer;
  if (hit && layer && s) {
    layer.setHighlight({ feature: hit.index });
    describe(s, hit.index).catch(console.error);
  }
});
