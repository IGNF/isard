/**
 * Panoramax: the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D. Their sequences and
 * photos drawn from Panoramax's own style (`vectorTiles({ style: panoramaxStyle() })`) over the city of OpenFreeMap's
 * Liberty style; a photo clicked read from its STAC API (`panoramaxPicture`) and standing where it was taken, facing
 * its way (`map.addPhoto`). From there, the eye in its place (`setFirstPerson`), the photo left of the cursor and the
 * 3D map right of it (`setSwipe`, the line dragged); a 360° photo's sequence walked in instead (`addPanoramas` of its
 * photos: each projected onto the city around, the wheel, Z and S going from one to the next); the photos before and
 * after it in its sequence a click away.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import {
  type ModelLayer,
  OPENFREEMAP_STYLES,
  type Panoramas,
  type PanoramaxPicture,
  panoramaxPanoramas,
  panoramaxPhoto,
  panoramaxPicture,
  panoramaxSequence,
  panoramaxStyle,
} from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

/** A flat photo taken from a survey car by the Place de l'Opéra, facing east */
const FIRST = 'c65dc14c-bb7f-40e2-9c2e-6a7dacbf40c6';

/** Panoramax's dots and lines thinner: its photos follow each other every few metres */
const SMALLER = {
  geovisio_pictures: { 'circle-radius': ['interpolate', ['linear'], ['zoom'], 15, 2, 18, 4, 21, 7] },
  geovisio_sequences: { 'line-width': ['interpolate', ['linear'], ['zoom'], 10, 1, 16, 3, 20, 4] },
};

defineIsardMap();

const map = await mapElement().ready;
const city = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

city.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
city.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
city.labels();

const photos = map.vectorTiles({ style: panoramaxStyle() }).vectors();

Object.entries(SMALLER).forEach(([id, paint]) => {
  Object.entries(paint).forEach(([name, value]) => {
    photos.setPaintProperty(id, name, value);
  });
});

const panel = element('photo');
/** The photo shown, its layer, whether the eye stands in its place, and the last one asked for (a click while one
 * loads wins) */
const shown: { picture?: PanoramaxPicture; layer?: ModelLayer; there: boolean; asked: number } = {
  there: false,
  asked: 0,
};
/** Where the photo ends and the 3D map begins, from there: the line's x (CSS pixels from the map's left), dragged */
const curtain = { x: map.getContainer().clientWidth / 2 };
const line = element('line');

/** The 360° photos of the sequence walked in, as panoramas: one sequence at a time */
const walk: { sequence?: string; set?: Panoramas | undefined } = {};

/** The eye in a 360° photo, the photo projected onto the city around: its sequence read once around it, walked
 * along; nothing if another photo than the one of number `asked` was chosen while it was read */
const immerse = async (picture: PanoramaxPicture, asked: number) => {
  if (walk.sequence !== picture.sequence || !walk.set) {
    // The panoramas of the sequence before leave the map
    walk.set?.remove();
    walk.set = undefined;

    const pictures = await panoramaxSequence(picture.sequence, { around: picture.id });

    if (asked !== shown.asked) return;
    walk.set = map.addPanoramas({ photos: panoramaxPanoramas(pictures), backgroundDistance: 300 });
    walk.sequence = picture.sequence;
  }

  const index = walk.set.list.findIndex((p) => p.id === picture.id);

  await walk.set.enter({ index: Math.max(0, index) });
};

/** The point `metres` ahead of where a photo was taken, the way it looks */
const ahead = ({ lonLat: [lon, lat], heading }: PanoramaxPicture, metres: number): [number, number] => {
  const [north, east] = [metres * Math.cos((heading * Math.PI) / 180), metres * Math.sin((heading * Math.PI) / 180)];

  return [lon + east / (111320 * Math.cos((lat * Math.PI) / 180)), lat + north / 111320];
};

/** A button of the panel */
const button = (label: string, onClick: () => void, on = false): HTMLButtonElement => {
  const b = document.createElement('button');

  b.textContent = label;
  b.className = on ? 'on' : '';
  b.addEventListener('click', onClick);

  return b;
};

/** The panel: the photo, when and by whom, its licence; its neighbours, the eye in its place */
const describe = (picture: PanoramaxPicture) => {
  const image = document.createElement('img');
  const credit = document.createElement('p');
  const buttons = document.createElement('div');
  const go = (id: string | undefined) => id && show(id, shown.there).catch(console.error);

  image.src = picture.images.thumbnail;
  image.alt = `Panoramax ${picture.id}`;
  credit.className = 'credit';
  credit.textContent = `${new Date(picture.date).toLocaleDateString('en-GB', { dateStyle: 'long' })} · ${picture.producer} · ${picture.license}`;
  buttons.className = 'buttons';
  buttons.append(
    button('◀ Before', () => go(picture.previous)),
    button('After ▶', () => go(picture.next)),
    button('From there', () => show(picture.id, !shown.there, picture).catch(console.error), shown.there),
  );
  panel.replaceChildren(image, credit, buttons);
};

/**
 * A photo by its id standing where it was taken, in place of the one before: seen from above and behind it, 15
 * metres ahead of its camera; or `there`, the eye in its place looking through it, the photo 3 metres ahead (nothing
 * between)
 */
const show = async (id: string, there: boolean, known?: PanoramaxPicture) => {
  const asked = ++shown.asked;
  const picture = known ?? (await panoramaxPicture(id));

  if (asked !== shown.asked) return;

  // A 360° photo from there: its sequence walked in
  if (there && picture.projection === 'equirectangular') {
    shown.layer?.remove();
    Object.assign(shown, { picture, layer: undefined, there });
    map.setSwipe(undefined);
    line.hidden = true;
    describe(picture);
    await immerse(picture, asked);

    return;
  }
  walk.set?.exit();
  const layer = await map.addPhoto({ ...panoramaxPhoto(picture), distance: there ? 3 : 15 });

  if (asked !== shown.asked) {
    layer.remove();

    return;
  }
  shown.layer?.remove();
  Object.assign(shown, { picture, layer, there });
  if (there) {
    // Its field of view up and down, from its width's (a flat photo: a 360° one is walked in, above)
    const fov = (2 * Math.atan(Math.tan((picture.fov * Math.PI) / 360) / picture.aspect) * 180) / Math.PI;

    map.setFirstPerson({ lonLat: picture.lonLat, height: 2, bearing: picture.heading, fov });
    map.setSwipe({ position: curtain.x, layers: [layer] });
    line.style.left = `${curtain.x}px`;
  } else {
    map.setFirstPerson(undefined);
    map.setSwipe(undefined);
    // Above and behind it, looking its way: the photo before the street it shows
    map.setCamera({ center: ahead(picture, 25), zoom: 18.6, pitch: 70, bearing: picture.heading });
  }
  line.hidden = !there;
  describe(picture);
};

// A photo's dot clicked: that photo
map.on('click', async ({ point }) => {
  const feature = (await map.pickFeature(point, { layers: [photos], radius: 4 }))?.feature;
  const id =
    feature && 'layer' in feature && feature.layer === 'geovisio_pictures' ? feature.properties?.id : undefined;

  if (typeof id === 'string') show(id, shown.there).catch(console.error);
});
// From there: the photo left of the line, the 3D map right of it; the line dragged
line.addEventListener('pointerdown', (e) => {
  line.setPointerCapture(e.pointerId);

  const move = (m: PointerEvent) => {
    const width = map.getContainer().clientWidth;

    curtain.x = Math.max(0, Math.min(width, m.clientX - map.getContainer().getBoundingClientRect().left));
    line.style.left = `${curtain.x}px`;
    if (shown.layer) map.setSwipe({ position: curtain.x, layers: [shown.layer] });
  };
  const up = () => {
    line.removeEventListener('pointermove', move);
    line.removeEventListener('pointerup', up);
  };

  line.addEventListener('pointermove', move);
  line.addEventListener('pointerup', up);
  e.preventDefault();
});

await show(FIRST, false);
