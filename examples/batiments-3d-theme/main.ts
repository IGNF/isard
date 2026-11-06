/**
 * Bâtiments 3D by an attribute: the IGN's buildings in 3D (3D Tiles) colored by their BD TOPO attributes, a thematic
 * map (`featureColor`: each building's color from its properties, read by its feature's number on the GPU): by use, by
 * height or by age, changed at run time (`setStyle`). Each tile is colored before it is drawn, never a frame in the
 * layer's color as the tiles refine. The buildings' heights are altitudes, hence the relief.
 */
import { batiments3d, GeoMap } from 'isard';
import { isTheme, THEMES } from '../shared/batiments-3d-theme.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.3322, 48.8705],
  zoom: 16.6,
  pitch: 55,
  bearing: -20,
  basemap: 'ign-plan-grey',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
});
const theme = element('theme', HTMLSelectElement);
const buildings = map.addTiles3d(batiments3d({ featureColor: THEMES.use.color }));

/** The theme chosen: the buildings colored by it, its legend */
const show = () => {
  const chosen = THEMES[isTheme(theme.value) ? theme.value : 'use'];

  buildings.setStyle({ featureColor: chosen.color });
  element('legend').replaceChildren(
    ...chosen.legend.map(([label, swatch]) => {
      const item = document.createElement('span');
      const mark = document.createElement('i');

      mark.style.background = swatch;
      item.append(mark, label);

      return item;
    }),
  );
};

theme.addEventListener('change', show);
show();
