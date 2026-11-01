/**
 * A section box: buildingSMART's sample building (its architecture, its structure, its ventilation; IFC files read in
 * the page by `loadIfc`, placed by their own georeferencing) cut by a box (`setClipBox`). What lies inside the box is
 * cut, all around it stays: from 1.5 m above the floor up, the roof and the top of the walls taken away, the rooms
 * seen from above, the walls' sections filled. Or what lies outside it, as a BIM viewer's section box. Its handles size
 * it (a disc on each face) and move it (the one at its middle); the map tells each change (`'clipbox'`). A slider
 * turns it. Standing inside (`setFirstPerson`), the eye looks all around, up to the sky; the garden and the terrain
 * around it are the ground.
 */
import { type ClipBox, GeoMap, loadIfc } from 'isard';
import { element } from '../shared/page.ts';

const FILES =
  'https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/';
/** The building's files, and its garden and the terrain around it: the ground it stands on */
const DISCIPLINES = [
  'Building-Architecture',
  'Building-Structural',
  'Building-Hvac',
  'Building-Landscaping',
  'Infra-Landscaping',
];

const map = await GeoMap.create(element('map'), {
  center: [179.0801, -8.46221],
  zoom: 21.2,
  pitch: 55,
  bearing: 20,
  // Tilted down to the horizon, to look along the cut from the ground
  maxPitch: 85,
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

/** The box at first: over the building, along its walls, from 1.5 m above its floor (3.55 m under its georeferenced
 * origin) to over its roof: a plan's cut */
const box: ClipBox = {
  position: place?.lonLat ?? [179.08014, -8.4622],
  altitude: (place?.elevation ?? 0) - 2.05,
  altitudeReference: 'sea',
  size: [16, 20, 6],
  heading: place?.heading ?? 0,
  cut: 'inside',
  handles: true,
};

map.setClipBox(box);

/** The box as the handles and the buttons leave it */
const state = { box, on: true };
const show = () => {
  map.setClipBox(state.on ? state.box : undefined);
  element('inside').classList.toggle('on', state.on && state.box.cut === 'inside');
  element('outside').classList.toggle('on', state.on && state.box.cut === 'outside');
  element('off').classList.toggle('on', !state.on);
  element('size').textContent = state.box.size.map((m) => `${m.toFixed(1)} m`).join(' × ');
};

map.on('clipbox', (moved) => {
  state.box = moved;
  show();
});
element('inside').addEventListener('click', () => {
  state.box = { ...state.box, cut: 'inside' };
  state.on = true;
  show();
});
element('outside').addEventListener('click', () => {
  state.box = { ...state.box, cut: 'outside' };
  state.on = true;
  show();
});
element('off').addEventListener('click', () => {
  state.on = false;
  show();
});
/** Standing inside: the next click puts the eye there, 1.6 m above the floor (3.55 m under the georeferenced origin),
 * a drag turning it all around, up to the sky; again, back to turning around the map */
const eye = { picking: false };

element('stand').addEventListener('click', () => {
  if (map.firstPerson) {
    map.setFirstPerson(undefined);
    element('stand').textContent = 'Stand inside';

    return;
  }
  eye.picking = true;
  element('stand').textContent = 'Click where to stand';
});
map.on('click', ({ lonLat }) => {
  if (!eye.picking || !lonLat) return;
  eye.picking = false;
  map.setFirstPerson({ lonLat, height: (place?.elevation ?? 0) - 3.55 + 1.6, bearing: map.getCamera().bearing });
  element('stand').textContent = 'Back to the map';
});
element('heading', HTMLInputElement).addEventListener('input', (e) => {
  if (!(e.target instanceof HTMLInputElement)) return;
  state.box = { ...state.box, heading: (place?.heading ?? 0) + Number(e.target.value) };
  show();
});
show();
