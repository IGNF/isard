/**
 * Tiles carried in MBTiles files (#267): Briançon's area as PLAN IGN's images and as OpenFreeMap's vector tiles, each
 * an MBTiles file (a SQLite database) read in place (`map.addMbtiles`): its pages fetched by range requests as the
 * tiles need them, never the whole file, in the page for the images and in the map's workers for the vector tiles.
 * A file dropped on the page reads the same from its `blob:` URL. No other basemap: the files are the map.
 */
import { GeoMap, type RasterLayer, type VectorTiles } from 'isard';
import { CAMERA, FILES, type FileKind, KINDS, NAMES } from '../shared/mbtiles.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'none', projection: 'mercator' });
const buttons = element('kinds');
let shown: RasterLayer | VectorTiles | undefined;

/** One of the files on the map, its button pressed */
const show = async (kind: FileKind) => {
  shown?.remove();
  shown = await map.addMbtiles({ url: FILES[kind] });
  [...buttons.children].forEach((button) => {
    button.classList.toggle('on', button.textContent === NAMES[kind]);
  });
};

KINDS.forEach((kind) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = NAMES[kind];
  button.addEventListener('click', () => void show(kind));
  buttons.append(button);
});
await show(new URLSearchParams(location.search).get('kind') === 'vector' ? 'vector' : 'images');
