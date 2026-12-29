/**
 * A georeferenced BIM scene: buildingSMART's sample scene, one IFC file per discipline, each read by the models layer
 * (`addModels({ url, format: 'ifc' })`) and placed by its own georeferencing (`IfcMapConversion` in UTM zone 60 south:
 * `getIfc().place`, its position and heading from the map conversion and the grid's convergence), at its height above
 * the sea (`altitudeReference: 'sea'`): the files fit together. Each shown or hidden (`setInstances`); an element
 * clicked highlighted, its IFC properties shown.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import type { ModelLayer } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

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

defineIsardMap();

const map = await mapElement().ready;

/** A file, its name, its layer and whether it is shown */
interface File {
  name: string;
  layer: ModelLayer;
  shown: boolean;
}

/** A file shown (where its file places it) or hidden (no instance) */
const toggle = (file: File, button: HTMLButtonElement) => {
  file.shown = !file.shown;
  file.layer.setInstances(file.shown ? undefined : []);
  button.className = file.shown ? 'on' : '';
};

// A file and a button each, in their order; the buttons enabled once the files are read
const entries = DISCIPLINES.map(([name, label]) => {
  const button = document.createElement('button');
  const file: File = {
    name,
    layer: map.addModels({ url: `${FILES}${name}.ifc`, format: 'ifc', altitudeReference: 'sea' }),
    shown: true,
  };

  button.textContent = label;
  button.className = 'on';
  button.disabled = true;
  button.addEventListener('click', () => toggle(file, button));
  element('files').append(button);

  return { file, button };
});
const files = entries.map((e) => e.file);

await map.whenIdle();
entries.forEach(({ file, button }) => {
  button.disabled = !file.layer.getIfc()?.place;
});
element('element').innerHTML = '<p class="credit">Click an element.</p>';

/** The layer whose element is highlighted */
const highlighted: { layer: ModelLayer | undefined } = { layer: undefined };

// An element clicked: highlighted, its properties shown
map.on('click', async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: files.map((f) => f.layer) });
  const layer = hit?.layer as ModelLayer | undefined;
  const file = layer && files.find((f) => f.layer === layer);

  highlighted.layer?.setHighlight(undefined);
  highlighted.layer = layer;
  if (!hit || !layer || !file) return;
  layer.setHighlight({ feature: hit.index });

  const { class: type, name, storey: _storey, ...sets } = hit.feature?.properties ?? {};
  const title = document.createElement('p');
  const kind = document.createElement('b');
  const table = document.createElement('table');

  // As text, not HTML: these names come from the file
  kind.textContent = String(type ?? '');
  title.append(kind, ` ${name ?? ''} · ${file.name}`);
  Object.entries(sets).forEach(([set, values]) => {
    const head = document.createElement('th');

    head.colSpan = 2;
    head.textContent = set;
    table.insertRow().append(head);
    Object.entries(values as Record<string, unknown>).forEach(([key, value]) => {
      const row = table.insertRow();

      row.insertCell().textContent = key;
      row.insertCell().textContent = String(value);
    });
  });
  element('element').replaceChildren(title, table);
});
