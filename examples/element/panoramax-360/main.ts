/**
 * Panoramax 360°: a walk in the 360° photos of Panoramax along the Louvre (a survey car's sequence of the IGN's
 * instance), each projected onto OpenFreeMap's city around (`addPanoramas({ photos })` of `panoramaxPanoramas`). The
 * sequence read around its first photo (`panoramaxSequence(…, { around })`: a day's drive, thousands of photos), the
 * eye in its place: the drag looks around, the wheel, Z and S or the buttons go to the next photos; Leave goes up.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { OPENFREEMAP_STYLES, type PanoramaxPicture, panoramaxPanoramas, panoramaxSequence } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

/** A survey car's 360° photos of 8 May 2025, and the one the walk starts at: rue de Rivoli, by the Louvre */
const SEQUENCE = '9fe7f3ab-14e3-4174-8731-b06e31d9577b';
const START = 'b0b8a672-d1a8-4625-9ae3-7a104bb98b2d';

defineIsardMap();

const map = await mapElement().ready;
const city = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

// The buildings the photos are projected onto, solid; the trees and the labels
city.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
city.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
city.labels();

// Some 300 photos before the first and as many after it, as panoramas
const pictures = await panoramaxSequence(SEQUENCE, { around: START, max: 600 });
const byId = new Map<string, PanoramaxPicture>(pictures.map((p) => [p.id, p]));
const panoramas = await map.addPanoramas({ photos: panoramaxPanoramas(pictures), backgroundDistance: 300 });
const walking = { on: true, shown: -1 };

/** The panel: the photo walked in, when and by whom, its licence; where it stands in the walk */
const describe = () => {
  const pano = panoramas.current;
  const picture = pano && byId.get(String(pano.id));

  if (!pano || !picture || pano.index === walking.shown) return;
  walking.shown = pano.index;
  element('thumbnail', HTMLImageElement).src = picture.images.thumbnail;
  element('credit').textContent = [
    `${pano.index + 1} of ${panoramas.list.length}`,
    new Date(picture.date).toLocaleDateString('en-GB', { dateStyle: 'long' }),
    picture.producer,
    picture.license,
  ].join(' · ');
};

/** The next photo (`by` 1) or the one before (-1): walked to, or shown from above */
const step = (by: number) => () => {
  const next = ((panoramas.current?.index ?? 0) + by + panoramas.list.length) % panoramas.list.length;

  (walking.on ? panoramas.go(next) : panoramas.show(next)).then(describe, console.error);
};

element('forward').addEventListener('click', step(1));
element('back').addEventListener('click', step(-1));
element('walk').addEventListener('click', async () => {
  walking.on = !walking.on;
  element('walk').textContent = walking.on ? 'Leave' : 'Walk in';
  if (walking.on) await panoramas.enter({ index: panoramas.current?.index ?? 0 });
  else {
    const index = panoramas.current?.index ?? 0;

    // Above the street, the photo still projected onto it
    panoramas.exit();
    await panoramas.show(index);
  }
});
// The photo walked in changes with the wheel, the keys, a click: the panel follows
map.on('move', describe);

await panoramas.enter({
  index: Math.max(
    0,
    panoramas.list.findIndex((p) => p.id === START),
  ),
});
describe();
