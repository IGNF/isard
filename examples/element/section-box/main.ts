/**
 * A section box: the KIT's FZK-Haus, a house of two storeys under a gabled roof, its IFC file read in the page by
 * `loadIfc` and set on its plot in Karlsruhe (its `IfcSite`'s latitude, longitude and true north), cut by a volume
 * (`setClipVolume`): a box, a cylinder or a prism on a polygon. What lies inside it is cut, all around it stays: from
 * 1.2 m above the ground floor up, the roof and the attic taken away, the rooms seen from above, the walls' sections
 * filled. Or what lies outside it, as a BIM viewer's section box. Its handles size it (a disc on each of a box's
 * faces, on a cylinder's rim, on each of a polygon's vertices, on its top and bottom) and move it (the one at its
 * middle); the map tells each change (`'clipvolume'`). Standing inside (`setFirstPerson`), the eye looks all around,
 * up to the sky. Orthographic (`setOrthographic`): the cut seen through parallel rays, as a plan or an elevation.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { type ClipVolume, type LonLat, loadIfc } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

const HOUSE = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/AC20-FZK-Haus.ifc';

const model = await loadIfc(HOUSE);
const place = model.place ?? { lonLat: [8.436539, 49.100435], heading: -50, elevation: 110, from: 'site' };
defineIsardMap();

const map = await mapElement().ready;
const instance = { lonLat: place.lonLat, heading: place.heading };

// Its storeys meshed and shown as they come: the plot, the ground floor, the attic and the roof
for (const storey of model.storeys) {
  map.addModels({ data: await storey.load(), instances: [instance] });
}

/** A position `east` and `north` metres from another */
const offset = ([lon, lat]: LonLat, east: number, north: number): LonLat => [
  lon + east / (111320 * Math.cos((lat * Math.PI) / 180)),
  lat + north / 110574,
];
/** The house's middle: 11.9 m east and 1.75 m north of the file's origin, at a corner of its plot */
const middle = offset(place.lonLat, 11.9, 1.75);

/**
 * A volume of each shape over the house, from 1.2 m above its ground floor to over its roof: a plan's cut. A box along
 * its walls, a cylinder around it, a five-sided plot
 */
const volumeOf = (shape: ClipVolume['shape'], cut: 'inside' | 'outside'): ClipVolume => {
  const common = { altitude: 1.2, height: 7, cut, handles: true };

  if (shape === 'cylinder') return { shape, position: middle, radius: 8, ...common };
  if (shape === 'polygon') {
    const polygon = Array.from({ length: 5 }, (_, k) => {
      const a = (2 * Math.PI * k) / 5;

      return offset(middle, 9 * Math.sin(a), 9 * Math.cos(a));
    });

    return { shape, polygon, ...common };
  }

  return { shape, position: middle, width: 14, length: 12, heading: place.heading, ...common };
};

/** A volume's size in words */
const sizeOf = (volume: ClipVolume): string => {
  const high = `${volume.height.toFixed(1)} m high`;

  if (volume.shape === 'box') return `${volume.width.toFixed(1)} × ${volume.length.toFixed(1)} m, ${high}`;
  if (volume.shape === 'cylinder') return `radius ${volume.radius.toFixed(1)} m, ${high}`;

  return `${volume.polygon.length} vertices, ${high}`;
};

/** The volume as the handles and the buttons leave it */
const state = { volume: volumeOf('box', 'inside'), on: true };
const show = () => {
  const { volume, on } = state;

  map.setClipVolume(on ? volume : undefined);
  ['box', 'cylinder', 'polygon'].forEach((shape) => {
    element(shape).classList.toggle('on', volume.shape === shape);
  });
  element('inside').classList.toggle('on', on && volume.cut === 'inside');
  element('outside').classList.toggle('on', on && volume.cut === 'outside');
  element('off').classList.toggle('on', !on);
  element('size').textContent = sizeOf(volume);
};

map.on('clipvolume', (moved) => {
  state.volume = moved;
  show();
});
(['box', 'cylinder', 'polygon'] as const).forEach((shape) => {
  element(shape).addEventListener('click', () => {
    state.volume = volumeOf(shape, state.volume.cut ?? 'inside');
    state.on = true;
    show();
  });
});
(['inside', 'outside'] as const).forEach((cut) => {
  element(cut).addEventListener('click', () => {
    state.volume = { ...state.volume, cut };
    state.on = true;
    show();
  });
});
element('off').addEventListener('click', () => {
  state.on = false;
  show();
});

/** Standing inside: the next click puts the eye there, 1.6 m above the ground floor, a drag turning it all around, up
 * to the sky; again, back to turning around the map */
const eye = { picking: false };

element('stand').addEventListener('click', () => {
  if (map.getFirstPerson()) {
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
  map.setFirstPerson({ lonLat, height: 1.6, bearing: map.getCamera().bearing });
  element('stand').textContent = 'Back to the map';
});
// Through parallel rays: the walls' sections as on a plan, without vanishing lines
const projection = { orthographic: false };

element('orthographic').addEventListener('click', () => {
  projection.orthographic = !projection.orthographic;
  map.setOrthographic(projection.orthographic);
  element('orthographic').classList.toggle('on', projection.orthographic);
});
show();
