/**
 * A section box: buildingSMART's sample building (its architecture, its structure, its ventilation; IFC files read in
 * the page by `loadIfc`, placed by their own georeferencing) cut by a box (`setClipBox`). Outside the box everything
 * is cut, as in a BIM viewer: the rooms, the slabs and the ducts seen from above, the walls' sections filled; or inside
 * it, a cutaway into the building. Its handles size it (a disc on each face) and move it (the one under its foot);
 * the map tells each change (`'clipbox'`). A slider turns it.
 */
import { type ClipBox, GeoMap, loadIfc } from 'isard';
import { element } from '../shared/page.ts';

const FILES =
  'https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/';
const DISCIPLINES = ['Building-Architecture', 'Building-Structural', 'Building-Hvac'];

const map = await GeoMap.create(element('map'), {
  center: [179.0801, -8.46221],
  zoom: 21.2,
  pitch: 55,
  bearing: 20,
  basemap: 'osm-liberty',
});

/** Each file placed by its map conversion, its storeys meshed and shown as they come */
const read = async (name: string) => {
  const model = await loadIfc(`${FILES}${name}.ifc`);
  const place = model.place;

  if (!place) return undefined;

  const instance = { lonLat: place.lonLat, heading: place.heading, altitude: place.elevation };

  for (const storey of model.storeys) {
    map.addModels({ data: await storey.load(), instances: [instance], altitudeReference: 'sea' });
  }

  return place;
};

const [place] = await Promise.all(DISCIPLINES.map(read));

/** The box at first: around the building, along its walls, from under its floor (3.55 m under its georeferenced
 * origin) up to 1.5 m above it, a plan's cut */
const box: ClipBox = {
  position: place?.lonLat ?? [179.08014, -8.4622],
  altitude: (place?.elevation ?? 0) - 3.8,
  altitudeReference: 'sea',
  size: [16, 20, 1.75],
  heading: place?.heading ?? 0,
  cut: 'outside',
  handles: true,
};

map.setClipBox(box);

/** The box as the handles and the buttons leave it */
const state = { box, on: true };
const show = () => {
  map.setClipBox(state.on ? state.box : undefined);
  element('outside').classList.toggle('on', state.on && state.box.cut === 'outside');
  element('inside').classList.toggle('on', state.on && state.box.cut === 'inside');
  element('off').classList.toggle('on', !state.on);
  element('size').textContent = state.box.size.map((m) => `${m.toFixed(1)} m`).join(' × ');
};

map.on('clipbox', (moved) => {
  state.box = moved;
  show();
});
element('outside').addEventListener('click', () => {
  state.box = { ...state.box, cut: 'outside' };
  state.on = true;
  show();
});
element('inside').addEventListener('click', () => {
  state.box = { ...state.box, cut: 'inside' };
  state.on = true;
  show();
});
element('off').addEventListener('click', () => {
  state.on = false;
  show();
});
element('heading', HTMLInputElement).addEventListener('input', (e) => {
  if (!(e.target instanceof HTMLInputElement)) return;
  state.box = { ...state.box, heading: (place?.heading ?? 0) + Number(e.target.value) };
  show();
});
show();
