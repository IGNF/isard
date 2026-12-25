/**
 * A raster within an area: the coastal chart at sea, over the orthophotos the land keeps (`RasterOptions.mask`, the
 * communes of the coast its polygons, the chart outside them); its edge follows the coast at any zoom. A button turns
 * the mask over (`setMask`): the chart on the land. Two others take the mask from data on the map, cut by the engine
 * where it draws the ground: the water of OpenFreeMap's vector tiles (`mask: { vectorTiles, layer: 'water' }`), or the
 * altitudes of another raster layer (`mask: { raster, range }`). Opened with `#water` or `#altitudes`, it starts there.
 */
import { GeoMap, type RasterMask } from 'isard';
import { element } from '../shared/page.ts';
import { ABOVE_SEA, ALTITUDES, CAMERA, CHART, land } from '../shared/raster-mask.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'ign-ortho', projection: 'mercator' });
const polygons = await land();
const water = map.vectorTiles();
let outside = true;
let altitudes: ReturnType<typeof map.addRaster> | undefined;

/** What the mask is made of. The communes and the altitudes are the land, the vector tiles' water the sea: the chart
 * outside the ones, within the other */
const masks = {
  communes: (): RasterMask => ({ polygons, outside }),
  water: (): RasterMask => ({ vectorTiles: water, layer: 'water', outside: !outside }),
  altitudes: (): RasterMask => {
    // Loaded once asked for
    altitudes ??= map.addRaster(ALTITUDES);

    return { raster: altitudes, range: ABOVE_SEA, outside };
  },
};
type Source = keyof typeof masks;

const labels = { water: "Mask: the vector tiles' water", altitudes: 'Mask: the altitudes' };
const opened = location.hash.slice(1);
let source: Source = opened === 'water' || opened === 'altitudes' ? opened : 'communes';
const chart = map.addRaster({ ...CHART, mask: masks[source]() });

/** Has each button say what it does next */
const label = () => {
  element('turn').textContent = outside ? 'The chart on the land' : 'The chart at sea';
  for (const from of ['water', 'altitudes'] as const) {
    element(from).textContent = source === from ? 'Mask: the communes' : labels[from];
  }
};
const show = () => {
  chart.setMask(masks[source]());
  label();
};

label();
element('turn').addEventListener('click', () => {
  outside = !outside;
  show();
});
for (const from of ['water', 'altitudes'] as const) {
  element(from).addEventListener('click', () => {
    source = source === from ? 'communes' : from;
    show();
  });
}
