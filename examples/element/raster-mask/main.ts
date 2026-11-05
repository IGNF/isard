/**
 * A raster within an area: the coastal chart at sea, over the orthophotos the land keeps (`RasterOptions.mask`, the
 * communes of the coast its polygons, the chart outside them); its edge follows the coast at any zoom. A button turns
 * the mask over (`setMask`): the chart on the land.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { CHART, land } from '../../shared/raster-mask.ts';

defineIsardMap();

const map = await mapElement().ready;
const polygons = await land();
let outside = true;
const chart = map.addRaster({ ...CHART, mask: { polygons, outside } });

element('turn').addEventListener('click', () => {
  outside = !outside;
  chart.setMask({ polygons, outside });
  element('turn').textContent = outside ? 'The chart on the land' : 'The chart at sea';
});
