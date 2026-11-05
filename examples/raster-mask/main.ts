/**
 * A raster within an area: the coastal chart at sea, over the orthophotos the land keeps (`RasterOptions.mask`, the
 * communes of the coast its polygons, the chart outside them); its edge follows the coast at any zoom. A button turns
 * the mask over (`setMask`): the chart on the land.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, CHART, land } from '../shared/raster-mask.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'ign-ortho', projection: 'mercator' });
const polygons = await land();
let outside = true;
const chart = map.addRaster({ ...CHART, mask: { polygons, outside } });

element('turn').addEventListener('click', () => {
  outside = !outside;
  chart.setMask({ polygons, outside });
  element('turn').textContent = outside ? 'The chart on the land' : 'The chart at sea';
});
