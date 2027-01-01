/**
 * NITF files read by the NITF module (`isard_nitf_bg.wasm`, `bindings/nitf`: `isard-layers`' `xyz::nitf`, in the page
 * or in a worker alike), loaded beside the vector tiles module with the first NITF file, so that no other map loads
 * its JPEG decoder. A tile URL `nitf://<file>/<image>/{z}/{x}/{y}` names a tile of an image of a file; the layers of
 * a file are made by `nitf-layer.ts`.
 */

import type { Priority } from '../decoding/tasks.ts';
import initNitf, {
  __wbg_reset_state,
  readNitfTile,
  setRequestHeaders,
  setUrlCheck,
} from '../generated/wasm/isard_nitf.js';
import { moduleBeside } from './module-beside.ts';

/** The NITF module, loaded once, with the page's request rules */
const nitf = moduleBeside({
  file: 'isard_nitf_bg.wasm',
  init: initNitf,
  reset: __wbg_reset_state,
  setRequestHeaders,
  setUrlCheck,
});

/** The page's request rules given to the NITF module when they change, once it is loaded */
export const sendRulesToNitf = nitf.sendRules;

/** @internal A call of the NITF module, loaded first */
export const withNitf = nitf.call;

/** Whether a URL names a tile of a NITF file's image (`nitf://<file>/<image>/{z}/{x}/{y}`) */
export const isNitfTile = (url: string): boolean => url.startsWith('nitf://');

/** The picture of the tile at `url` (`nitf://<file>/<image>/{z}/{x}/{y}`), undefined past its image: made by the
 * NITF module where this is called, which reads the file whole the first time (for all its tiles: not
 * given up with the one that asked) */
export const nitfTilePicture = (url: string, priority: Priority): Promise<Uint8Array<ArrayBuffer> | undefined> =>
  withNitf(url, () => readNitfTile(url, priority));
