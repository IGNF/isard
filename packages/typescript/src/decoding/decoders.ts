/**
 * The decoders the decoding workers load on first use: isard's own modules, built from `legacy/crates/tiles3d` (a single
 * decoder in the browser and natively). Draco geometry (`KHR_draco_mesh_compression`, `3DTILES_draco_point_compression`)
 * by the Draco module, the 3D Tiles module decoding it too (`draco-core`); KTX2 / Basis Universal images
 * (`KHR_texture_basisu`) transcoded to the best compressed format the GPU reads by the KTX2 module (`basisu`, the
 * reference transcoder's port). Served beside the 3D Tiles module: no third-party request, no `blob:` script nor
 * `'unsafe-eval'` in the page's Content Security Policy.
 */

import { request } from '../util/fetch.ts';
import initBasis, { transcodeKtx2 as transcode } from '../wasm/isard_basis.js';
import initDraco, { decodeTile as decodeDracoTile } from '../wasm/isard_draco.js';
import type { CompressedTexture, EncodedTile, TextureFormats } from '../wasm/isard_tiles3d.js';

/** Where the decoding workers load the decoders' modules from (absolute URLs) */
export interface DecoderModules {
  /** The Draco module (`isard_draco_bg.wasm`), loaded with the first tile of Draco geometry */
  draco: string;
  /** The KTX2 module (`isard_basis_bg.wasm`), loaded with the first KTX2 image */
  basis: string;
}

let draco: Promise<unknown> | undefined;
let basis: Promise<unknown> | undefined;

/** A tile with Draco geometry, decoded by the Draco module (its Draco geometry decoded there) */
export const decodeWithDraco = async (
  modules: DecoderModules,
  bytes: Uint8Array,
  transform: Float64Array,
  yUp: boolean,
  spz: { view: number; data: Uint8Array }[] | undefined,
  quantized: boolean,
): Promise<EncodedTile> => {
  draco ??= initDraco({ module_or_path: request(modules.draco) });
  await draco;

  return decodeDracoTile(bytes, transform, yUp, undefined, spz, quantized);
};

/** A KTX2 image transcoded for the GPU by the KTX2 module */
export const transcodeKtx2 = async (
  modules: DecoderModules,
  formats: TextureFormats,
  bytes: Uint8Array,
): Promise<CompressedTexture> => {
  basis ??= initBasis({ module_or_path: request(modules.basis) });
  await basis;

  return transcode(bytes, formats);
};
