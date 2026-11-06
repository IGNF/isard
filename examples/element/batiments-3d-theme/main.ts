/**
 * Bâtiments 3D by an attribute: the IGN's buildings in 3D (3D Tiles) colored by their BD TOPO attributes, a thematic
 * map (`featureColor`: each building's color from its properties, read by its feature's number on the GPU): by use, by
 * height or by age, changed at run time (`setStyle`). Each tile is colored before it is drawn, never a frame in the
 * layer's color as the tiles refine. The buildings' heights are altitudes, hence the relief.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes (the relief set once
 * it is there), the map awaited from it (`ready`).
 */
import { batiments3d } from 'isard';
import { defineIsardMap } from 'isard/element';
import { isTheme, THEMES } from '../../shared/batiments-3d-theme.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

// The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
map.setTerrain({ model: 'ign' });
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
