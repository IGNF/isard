/**
 * IFC models: two BIM models read from their IFC files by the models layer (`addModels({ url, format: 'ifc' })`: web-ifc
 * in a worker, the elements' storeys, properties and place read by isard): the KIT's FZK-Haus where its file places it
 * (its site in Karlsruhe, turned by its true north), and buildingSMART's Duplex beside it. Storeys shown up to one
 * (`setStoreys`); an element clicked (`pickFeature`: the element under the point) highlighted (`setHighlight`), its IFC
 * attributes and property sets shown.
 */
import { GeoMap, type ModelLayer } from 'isard';
import { element } from '../shared/page.ts';

const FILES = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/';

// `#small`, for the visual tests: buildingSMART's Simple Scene architecture served next to the page (tests/visual/data,
// made by `python3 scripts/test/visual-tiles3d-data.py`) where its file places it, on no basemap
const small = location.hash === '#small';

const map = await GeoMap.create(element('map'), {
  ...(small
    ? { center: [179.08008, -8.46228] as [number, number], zoom: 18.4 }
    : { center: [8.43678, 49.10038], zoom: 19.1 }),
  pitch: 58,
  bearing: -20,
  basemap: small ? 'none' : 'osm-liberty',
});

/** A model, its name and its layer */
interface Shown {
  name: string;
  layer: ModelLayer;
}

/** FZK-Haus where its file places it (no instance given); the Duplex 40 metres east of it (its file puts it in Chicago) */
const SITE: [number, number] = [8.436539, 49.100435];
const east = 40 / (111320 * Math.cos((SITE[1] * Math.PI) / 180));
const shown: Shown[] = small
  ? [{ name: 'Architecture', layer: map.addModels({ url: '/data/ifc-small.ifc', format: 'ifc' }) }]
  : [
      { name: 'FZK-Haus', layer: map.addModels({ url: `${FILES}AC20-FZK-Haus.ifc`, format: 'ifc' }) },
      {
        name: 'Duplex',
        layer: map.addModels({
          url: `${FILES}duplex.ifc`,
          format: 'ifc',
          instances: [{ lonLat: [SITE[0] + east, SITE[1]] }],
        }),
      },
    ];

/** The storeys shown: up to the `level`-th from the lowest (each model's), all with `Infinity` */
const showUpTo = (level: number) => {
  shown.forEach((s) => {
    s.layer.setStoreys(Number.isFinite(level) ? level : undefined);
  });
  element('storeys')
    .querySelectorAll('button')
    .forEach((b, i, all) => {
      b.className = (i === all.length - 1 ? Number.POSITIVE_INFINITY : i) === level ? 'on' : '';
    });
};

const button = (label: string, level: number) => {
  const b = document.createElement('button');

  b.textContent = label;
  b.addEventListener('click', () => showUpTo(level));

  return b;
};

// Once the files are read: a button per storey (the most a model has), and all
await map.whenIdle();
const most = Math.max(...shown.map((s) => s.layer.getIfc()?.storeys.length ?? 0));

element('storeys').replaceChildren(
  ...Array.from({ length: most }, (_, i) => button(`≤ ${i + 1}`, i)),
  button('All', Number.POSITIVE_INFINITY),
);
showUpTo(Number.POSITIVE_INFINITY);
element('element').innerHTML = '<p class="credit">Click an element.</p>';

/** An element's properties as a table: its class and name, then each set */
const describe = (s: Shown, properties: Record<string, unknown>) => {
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
  const kind = document.createElement('b');
  const { class: type, name, storey, ...sets } = properties;

  // As text, not HTML: these names come from the file
  kind.textContent = String(type);
  title.append(kind, ` ${name} · ${s.name}, ${s.layer.getIfc()?.storeys[Number(storey)]?.name ?? ''}`);
  Object.entries(sets).forEach(([set, values]) => {
    row([set], true);
    Object.entries(values as Record<string, unknown>).forEach(([key, value]) => {
      row([key, String(value)]);
    });
  });
  element('element').replaceChildren(title, table);
};

/** The layer whose element is highlighted */
const highlighted: { layer: ModelLayer | undefined } = { layer: undefined };

// An element clicked: highlighted, its properties shown
map.on('click', async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: shown.map((s) => s.layer) });
  const layer = hit?.layer as ModelLayer | undefined;
  const s = layer && shown.find((m) => m.layer === layer);

  highlighted.layer?.setHighlight(undefined);
  highlighted.layer = layer;
  if (hit && layer && s) {
    layer.setHighlight({ feature: hit.index });
    if (hit.feature) describe(s, hit.feature.properties);
  }
});
