/**
 * 3D Tiles: the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, open data) over the IGN orthophoto, or the
 * tileset of any URL (the form, or `?url=` in the page's address): put in its place and framed once its root is read
 * (`bounds`, `fitBounds`).
 */
import { GeoMap, type Tiles3dLayer } from 'isard';
import { element } from '../shared/page.ts';

const LILLE = 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json';

// `#small`, for the visual tests: the photomesh's root tile alone served next to the page (tests/visual/data, made by
// `python3 scripts/test/visual-tiles3d-data.py`), the whole metropolis coarse, on no basemap
const small = location.hash === '#small';
const SMALL = '/data/tiles3d-small/tileset.json';

const map = await GeoMap.create(element('map'), {
  ...(small ? { center: [3.06, 50.64] as [number, number], zoom: 11.6 } : { center: [3.0635, 50.6366], zoom: 17 }),
  pitch: 55,
  bearing: 30,
  basemap: small ? 'none' : 'ign-ortho',
  projection: 'mercator',
});
const field = element('url', HTMLInputElement);
let mesh: Tiles3dLayer | undefined;
/** Why the tileset shown is not there, once known */
let failure = '';

/** The tileset of `url` in place of the one shown, framed once read (`frame`: Lille's at first not, the camera already
 * on it) */
const show = (url: string, frame = true) => {
  const layer = map.addTiles3d({ url, maxScreenSpaceError: 8 });

  mesh?.remove();
  mesh = layer;
  failure = '';
  field.value = url === LILLE ? '' : url;
  if (!frame) return;
  layer
    .bounds({ timeout: 20_000 })
    .then((box) => map.fitBounds(box, { pitch: 55, fly: true }))
    .catch(() => {
      if (mesh === layer)
        failure = 'The tileset could not be read: its URL, or its server not allowing this page (CORS)';
      map.requestRender();
    });
};

element('load').addEventListener('submit', (event) => {
  const url = field.value.trim();
  const address = new URL(location.href);

  event.preventDefault();
  if (url) address.searchParams.set('url', url);
  else address.searchParams.delete('url');
  history.replaceState(null, '', address);
  show(url || LILLE);
});
map.on('render', () => {
  const s = mesh?.stats();

  if (failure) element('tiles').textContent = failure;
  else if (s)
    element('tiles').textContent = `${s.drawn} tiles drawn, ${s.inFlight} loading, ${s.gpuMb.toFixed(0)} MB on the GPU`;
});
const given = new URLSearchParams(location.search).get('url');

show(small ? SMALL : (given ?? LILLE), given !== null && !small);
