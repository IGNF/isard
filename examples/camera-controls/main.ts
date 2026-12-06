/**
 * Camera controls: each gesture turned on or off (`gestures`, `map.setGestures`: the drag, the turn and its pivot,
 * the wheel, the double click, two fingers, the keys, the inertia) and their speeds, as iTowns' and MapLibre's controls
 * are set. At street level (`setFirstPerson`), a free flight on the keyboard: W, A, S, D (Z, Q, S, D on AZERTY), E and
 * Q up and down, Shift faster, the mouse looking around.
 */
import { GeoMap } from 'isard';
import { CAMERA, STREET, SWITCHES } from '../shared/camera-controls.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, projection: 'mercator', basemap: 'osm-liberty' });

// A checkbox a gesture, as the map has it
const switches = element('switches');

SWITCHES.forEach(([gesture, label]) => {
  const box = document.createElement('input');
  const line = document.createElement('label');

  box.type = 'checkbox';
  box.checked = map.getGestures()[gesture];
  box.addEventListener('change', () => map.setGestures({ [gesture]: box.checked }));
  line.append(box, ` ${label}`);
  switches.append(line, document.createElement('br'));
});

// The speeds
(['zoomSpeed', 'rotateSpeed'] as const).forEach((speed) => {
  const range = element(speed);

  if (range instanceof HTMLInputElement) {
    range.addEventListener('input', () => map.setGestures({ [speed]: Number(range.value) }));
  }
});

// Down to the street and back: the keys fly the eye there once the map has the focus
const street = element('street');

street.addEventListener('click', () => {
  const down = !map.getFirstPerson();

  map.setFirstPerson(down ? STREET : undefined);
  street.textContent = down ? 'Back up' : 'Street level';
  map.getCanvas().focus();
});
