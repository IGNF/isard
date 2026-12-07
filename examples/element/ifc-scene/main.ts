/**
 * A georeferenced BIM scene: buildingSMART's sample scene, one IFC file per discipline, each read in the page
 * (`loadIfc` of `isard/formats`) and placed by its own georeferencing (`IfcMapConversion` in UTM zone 60 south:
 * `model.place`, its position and heading from the map conversion and the grid's convergence), at its height above
 * the sea (`altitudeReference: 'sea'`): the files fit together. Each shown or hidden; an element clicked highlighted,
 * its IFC properties shown.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { type IfcModel, loadIfc, type ModelInstance, type ModelLayer } from 'isard';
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

/** A file, where it stands and the layers of its storeys */
interface File {
  name: string;
  model: IfcModel;
  instance: ModelInstance;
  layers: ModelLayer[];
  shown: boolean;
}

const files: File[] = [];

/** A file shown or hidden: its storeys' instances, its button */
const toggle = (file: File, button: HTMLButtonElement) => {
  file.shown = !file.shown;
  file.layers.forEach((layer) => {
    layer.setInstances(file.shown ? [file.instance] : []);
  });
  button.className = file.shown ? 'on' : '';
};

/** A file read, placed by its map conversion, its storeys meshed and shown as they come */
const read = async (name: string, button: HTMLButtonElement) => {
  const model = await loadIfc(`${FILES}${name}.ifc`);
  const place = model.place;

  if (!place) return;

  const file: File = {
    name,
    model,
    instance: { lonLat: place.lonLat, heading: place.heading, altitude: place.elevation },
    layers: [],
    shown: true,
  };

  files.push(file);
  button.disabled = false;
  button.addEventListener('click', () => toggle(file, button));
  for (const storey of model.storeys) {
    const data = await storey.load();

    file.layers.push(map.addModels({ data, instances: file.shown ? [file.instance] : [], altitudeReference: 'sea' }));
  }
};

// A button a file, in their order, each enabled once its file is read
const reading = DISCIPLINES.map(([name, label]) => {
  const button = document.createElement('button');

  button.textContent = label;
  button.className = 'on';
  button.disabled = true;
  element('files').append(button);

  return read(name, button);
});

Promise.all(reading)
  .then(() => {
    element('element').innerHTML = '<p class="credit">Click an element.</p>';
  })
  .catch(console.error);

/** The layer whose element is highlighted */
const highlighted: { layer: ModelLayer | undefined } = { layer: undefined };

// An element clicked: highlighted, its properties shown
map.on('click', async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: files.flatMap((f) => f.layers) });
  const layer = hit?.layer as ModelLayer | undefined;
  const file = layer && files.find((f) => f.layers.includes(layer));

  highlighted.layer?.setHighlight(undefined);
  highlighted.layer = layer;
  if (!hit || !layer || !file) return;
  layer.setHighlight({ feature: hit.index });

  const e = file.model.elements[hit.index];
  const properties = await file.model.properties(hit.index);
  const title = document.createElement('p');
  const table = document.createElement('table');

  title.innerHTML = `<b>${e?.type ?? ''}</b> ${e?.name ?? ''} · ${file.name}`;
  Object.entries(properties).forEach(([set, values]) => {
    const head = table.insertRow().insertCell();

    head.outerHTML = `<th colspan="2">${set}</th>`;
    Object.entries(values).forEach(([key, value]) => {
      const row = table.insertRow();

      row.insertCell().textContent = key;
      row.insertCell().textContent = String(value);
    });
  });
  element('element').replaceChildren(title, table);
});
