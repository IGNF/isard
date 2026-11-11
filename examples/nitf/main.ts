/**
 * NITF images (#267, NITF 2.1, STANAG 4545): Briançon in two files, each image placed by its corners as a raster layer
 * (`map.addNitf`) and reprojected as a WMTS in another grid is. A CADRG-like frame of PLAN IGN (vector quantization:
 * its RPF sections, 6 × 6 subframes of 12-bit codes into 4 × 4 kernels into 216 colors), and IGN's ortho in JPEG
 * blocks. Each file read whole, its blocks decoded in the map's workers, coarser levels drawn from them. A file
 * dropped on the page reads the same from its `blob:` URL.
 */
import { GeoMap, type RasterLayer } from 'isard';
import { CAMERA, FILES, type FileKind, IGN, KINDS, NAMES } from '../shared/nitf.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, projection: 'mercator' });
const buttons = element('kinds');
let shown: RasterLayer[] = [];

/** One of the files on the map, its button pressed */
const show = async (kind: FileKind) => {
  shown.forEach((layer) => {
    layer.remove();
  });
  shown = await map.addNitf({ url: FILES[kind], attribution: IGN });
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
await show(new URLSearchParams(location.search).get('kind') === 'jpeg' ? 'jpeg' : 'cadrg');
