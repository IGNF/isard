/**
 * The tiles of a vector source in another grid (`ogcSource` with a `tileMatrixSet`: a `regrid:` tile URL) made into
 * Web Mercator tiles by the regrid module (`isard_regrid_bg.wasm`, `bindings/regrid`: `isard-layers`'
 * `vector_tiles::regrid`), loaded beside the vector tiles module with the first such tile, so that no other map loads
 * the projections.
 */

import initRegrid, { __wbg_reset_state, regriddedTile as made } from '../wasm/isard_regrid.js';
import { moduleBeside } from './module-beside.ts';

/** The regrid module, loaded once; it makes no request of its own, so the page's request rules are not its concern */
const regrid = moduleBeside({
  file: 'isard_regrid_bg.wasm',
  init: initRegrid,
  reset: __wbg_reset_state,
  setRequestHeaders: () => undefined,
  setUrlCheck: () => undefined,
});

/** Whether a URL names a tile of a source in another grid (`regrid:<source>/{z}/{x}/{y}`) */
export const isRegriddedTile = (url: string): boolean => url.startsWith('regrid:');

/** The bytes of the tile at `url` (`isRegriddedTile`), made from its source's tiles, each read by `read` (its bytes,
 * undefined for none there); undefined where the source has nothing */
export const regriddedTile = (
  url: string,
  read: (url: string) => Promise<Uint8Array | undefined>,
): Promise<Uint8Array<ArrayBuffer> | undefined> => regrid.call(url, () => made(url, read));
