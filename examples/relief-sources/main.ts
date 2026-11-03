/**
 * A relief of several sources: the IGN's terrain model (RGE ALTI, France only) composed over the worldwide Terrain
 * Tiles, where the IGN's has no altitudes (Italy and Switzerland, beyond the Mont Blanc); then a pit dug within a
 * polygon (`mode: 'subtract'`). `terrain: { sources }` lays each source over those before it, in the tiles of the
 * relief: the image draped over it and `elevationAt` follow the composed surface.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { ATTRIBUTION, CAMERA, RELIEFS, SENTINEL } from '../shared/relief-sources.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'osm-positron',
  terrain: RELIEFS[1]?.terrain ?? true,
  projection: 'mercator',
});

map.addRaster({ url: SENTINEL, attribution: ATTRIBUTION });

const buttons = RELIEFS.map(({ name }, i) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = name;
  button.addEventListener('click', () => show(i));

  return button;
});
/** One of the reliefs in the place of the other */
const show = (i: number) => {
  const relief = RELIEFS[i];

  if (!relief) return;
  map.setTerrain(relief.terrain);
  map.flyTo(relief.camera, { duration: 2500 });
  buttons.forEach((button, k) => {
    button.classList.toggle('on', k === i);
  });
};

element('reliefs').replaceChildren(...buttons);
buttons[1]?.classList.add('on');
