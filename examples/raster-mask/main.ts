/**
 * A raster within an area: the coastal chart at sea, over the orthophotos the land keeps (`RasterOptions.mask`, the
 * communes of the coast its polygons, the chart outside them); its edge follows the coast at any zoom. A button turns
 * the mask over (`setMask`): the chart on the land. Another takes the mask from data on the map: the water of
 * OpenFreeMap's vector tiles (`mask: { vectorTiles, layer: 'water' }`), drawn for each tile by their workers, the
 * tiles out of it not fetched.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, CHART, land } from '../shared/raster-mask.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'ign-ortho', projection: 'mercator' });
const polygons = await land();
let outside = true;
// The communes (WFS polygons, the land), or the vector tiles' water (the sea): the chart outside the one, within the
// other
let fromWater = false;
const water = map.vectorTiles();
const chart = map.addRaster({ ...CHART, mask: { polygons, outside } });
const mask = () =>
  chart.setMask(fromWater ? { vectorTiles: water, layer: 'water', outside: !outside } : { polygons, outside });

element('turn').addEventListener('click', () => {
  outside = !outside;
  mask();
  element('turn').textContent = outside ? 'The chart on the land' : 'The chart at sea';
});
element('source').addEventListener('click', () => {
  fromWater = !fromWater;
  mask();
  element('source').textContent = fromWater ? 'Mask: the communes' : "Mask: the vector tiles' water";
});
