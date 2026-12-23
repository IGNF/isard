/**
 * The 3D Tiles contents' task as a task worker runs it (`decoding/task-runner.ts`): the content downloaded and read by
 * the 3D Tiles module, its Draco geometry by the Draco module, a SOG file by the SOG module, its images prepared for
 * the GPU here (the browser decodes them; KTX2 by the KTX2 module). A model's glTF binary shares the images and the
 * Draco geometry (`city/worker/models.ts`).
 */

import { type Answer, moduleReady, type Running, setModules, textureFormats } from '../../decoding/task-modules.ts';
import type { PreparedImage } from '../../decoding/tasks.ts';
import initDraco, { decodeDraco } from '../../wasm/isard_draco.js';
import initKtx2, { type CompressedTexture, transcodeKtx2 } from '../../wasm/isard_ktx2.js';
import initSog, { runTiles3dTask as runSogTask } from '../../wasm/isard_sog.js';
import initTiles3d, {
  compressImage,
  downloadTiles3dContent,
  dracoRequests,
  type EncodedImage,
  isSogFile,
  runTiles3dTask,
  setRequestHeaders,
  setUrlCheck,
} from '../../wasm/isard_tiles3d.js';

/** The 3D Tiles and glTF module, loaded once, given the page's request rules for its downloads */
export const tiles3dReady = (): Promise<unknown> =>
  moduleReady('tiles3d', initTiles3d, { setRequestHeaders, setUrlCheck });

/** The 3D Tiles module at `url` compiled ahead of the first task (`prepare`) */
export const prepareTiles3d = (url: string | URL): void => {
  setModules({ tiles3d: String(url) });
  tiles3dReady().catch(() => undefined);
};

/**
 * A decoded image compressed for the GPU with its mip levels, in BC1 or else ETC1 (read as ETC2 RGB): an eighth of
 * the memory of RGBA8. Undefined where the GPU has neither, or for an image with transparent pixels or sides that are
 * not multiples of 4 (kept as a bitmap); the bitmap closed otherwise
 */
const compressed = (bitmap: ImageBitmap): CompressedTexture | undefined => {
  const format = [textureFormats().s3tc && 0x83f0, textureFormats().etc && 0x9274].find((f) => typeof f === 'number');
  const { width, height } = bitmap;

  if (format === undefined || width % 4 !== 0 || height % 4 !== 0) return undefined;

  const context = new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true });

  if (!context) return undefined;

  context.drawImage(bitmap, 0, 0);

  const pixels = context.getImageData(0, 0, width, height).data;
  const texture = compressImage(new Uint8Array(pixels.buffer), width, height, format);

  if (!texture) return undefined;

  bitmap.close();

  return texture;
};

/** A KTX2 image transcoded for the GPU by the KTX2 module, loaded with the first KTX2 image */
const transcoded = async (image: Uint8Array) => {
  await moduleReady('ktx2', initKtx2);

  return transcodeKtx2(image, textureFormats());
};

/** A tile's or a model's images prepared for the GPU, one per index of its mesh's images: KTX2 transcoded, the others
 * decoded by the browser (an opaque one then compressed when `compress`, `compressed`); an image shared by primitives
 * is prepared once, the engine sharing its texture */
export const prepareImages = (images: EncodedImage[], compress: boolean): Promise<PreparedImage[]> =>
  Promise.all(
    images.map(
      async ({ data, mime }): Promise<PreparedImage> =>
        mime === 'image/ktx2'
          ? transcoded(data)
          : createImageBitmap(new Blob([data], { type: mime }), { premultiplyAlpha: 'none' }).then(
              (bitmap) => (compress && compressed(bitmap)) || bitmap,
            ),
    ),
  );

/** What a reply of prepared images transfers: each bitmap, each texture level's bytes */
export const imageTransfers = (images: PreparedImage[]): Transferable[] =>
  images.flatMap((image): Transferable[] => {
    if (!image) return [];

    return 'levels' in image ? image.levels.map((level) => level.data.buffer) : [image];
  });

/** The geometry of a content's Draco primitives, by the Draco module (loaded with the first content that has some);
 * none without */
export const dracoGeometries = async (bytes: Uint8Array) => {
  const requests = dracoRequests(bytes);

  if (requests.length === 0) return undefined;
  await moduleReady('draco', initDraco);

  return requests.map(decodeDraco);
};

/**
 * A 3D Tiles content's task (`Tiles3dTask`): its content downloaded by the 3D Tiles module (its `Fetch` port, the
 * page's request rules, aborted with the task), its Draco geometry decoded, the task run (a SOG file by the SOG
 * module, loaded with the first one), its tile's images prepared for the GPU; the words and the images transferred
 */
export const runTiles3d = async (input: Uint8Array<ArrayBuffer>, { signal }: Running): Promise<Answer> => {
  await tiles3dReady();

  const content = await downloadTiles3dContent(input, signal);

  // Nothing at its URL, or a URL refused: the words already
  if (content instanceof BigUint64Array) return [{ task: 'tiles3d', words: content, attached: [] }, [content.buffer]];

  const sogFile = isSogFile(content);
  const geometries = sogFile ? undefined : await dracoGeometries(content);

  if (sogFile) await moduleReady('sog', initSog);

  const { words, images, compress } = (sogFile ? runSogTask : runTiles3dTask)(input, content, geometries);
  const attached = await prepareImages(images, compress);

  return [{ task: 'tiles3d', words, attached }, [words.buffer, ...imageTransfers(attached)]];
};
