/** The task of a vector tile of `vectors()`, as the engine starts it (`isard_layers::vector_tiles::task`): the tile
 * its input names, downloaded through the worker's cache of decoded tiles, then prepared in one call of the vector
 * tiles module (`runVectorTileTask`: styled under the style the engine broadcast, cut to the tile, made ready for the GPU
 * and packed into one buffer handed over to the page; or its styles alone packed, the task restyling the tile) */

import {
  labelVectorTile,
  runVectorTileTask,
  VectorTileTaskStyle as TaskStyle,
  type VectorTileTaskStyle,
} from '../../wasm/isard_vector_tiles.js';
import { loadVectorTilesModule, recoverFromTrap, vectorTilesModule } from './module.ts';
import type { TileLabelArrays, TileVectors, WorkOf } from './protocol.ts';
import { aborted, tile, tileBytes } from './tiles.ts';

/** The style a vector layer's engine broadcast (`setVectorTileStyle`), by the layer's key: its bytes and version, and
 * compiled by the module for the instance it belongs to (made again after a trap) */
const styles = new Map<
  string,
  { version: number; bytes: Uint8Array; compiled?: { value: VectorTileTaskStyle; instance: number } }
>();

/** Operators of the styles' expressions the module does not know, already reported */
const unsupported = new Set<string>();

/** The style of layer `key`, version `version`, from now on (in place of the one before) */
export const setTaskStyle = (key: string, version: number, bytes: Uint8Array): void => {
  dropTaskStyle(key);
  styles.set(key, { version, bytes });
};

/** The style of layer `key` no longer used: freed */
export const dropTaskStyle = (key: string): void => {
  const compiled = styles.get(key)?.compiled;

  if (compiled?.instance === vectorTilesModule.instance) compiled.value.free();
  styles.delete(key);
};

/** Layer `key`'s style compiled by the module: once, and again after a trap of the module; an operator it does not
 * know reported once */
const compiledStyle = (key: string): VectorTileTaskStyle => {
  const style = styles.get(key);

  if (!style) throw new Error(`isard: no vector tile style ${key}`);
  if (style.compiled?.instance === vectorTilesModule.instance) return style.compiled.value;

  const value = new TaskStyle(style.version, style.bytes);

  value
    .unsupported()
    .filter((op) => !unsupported.has(op))
    .forEach((op) => {
      unsupported.add(op);
      console.warn(`isard: the style expression "${op}" is not supported`);
    });
  style.compiled = { value, instance: vectorTilesModule.instance };

  return value;
};

/** A call of the vector tiles module; a trap of it (its instance made again) an error of the task */
const moduleCall = <T>(call: () => T): T => {
  try {
    return call();
  } catch (error) {
    if (recoverFromTrap(error))
      throw new Error('isard: the vector tiles module trapped on a vector tile', { cause: error });

    throw error;
  }
};

/** The bytes of a task's source tile (empty: no tile there), through the worker's cache; undefined if the request was
 * aborted */
const sourceBytes = async (work: WorkOf<'vectors'>): Promise<Uint8Array | undefined> => {
  if (!(await loadVectorTilesModule())) throw new Error('isard: no vector tiles module to prepare a vector tile');

  const url = moduleCall(() => compiledStyle(work.key).sourceUrl(work.input));
  const layers = await tile(url, work.priority, work.id);

  if (aborted.has(work.id)) return undefined;

  return (layers && tileBytes.get(layers)) ?? new Uint8Array();
};

/** The tile of task `work` prepared and packed, with its source tile's bytes if the task asks for them, or its styles
 * alone if the task restyles it; undefined if the request was aborted */
export const tileVectors = async (work: WorkOf<'vectors'>): Promise<TileVectors | undefined> => {
  const bytes = await sourceBytes(work);

  if (!bytes) return undefined;

  return moduleCall(() => {
    const t = runVectorTileTask(compiledStyle(work.key), work.input, bytes, Float64Array.from(work.covered ?? []));
    const read = { packed: t.packed(), patterns: t.patterns() };

    t.free();

    return read;
  });
};

/** The labels of the source's tile a `labels` work names, evaluated at its zoom, under the labels' style the page
 * broadcast (`key`): their texts shaped and their icons laid out by the vector tiles module, which fetches the glyph
 * ranges they lack; undefined if the request was aborted */
export const tileLabels = async (work: WorkOf<'labels'>): Promise<TileLabelArrays | undefined> => {
  if (!(await loadVectorTilesModule())) throw new Error('isard: no vector tiles module to label a vector tile');

  const url = moduleCall(() => compiledStyle(work.key).tileUrl(work.z, work.x, work.y));
  const layers = await tile(url, work.priority, work.id);

  if (aborted.has(work.id)) return undefined;

  const bytes = (layers && tileBytes.get(layers)) ?? new Uint8Array();
  const style = compiledStyle(work.key);
  const labelled = await moduleCall(() =>
    labelVectorTile(style, work.z, work.x, work.y, work.zoom ?? work.z, work.roofs === true, bytes),
  );
  const read: TileLabelArrays = {
    layers: labelled.layers(),
    anchors: labelled.anchors(),
    boxes: labelled.boxes(),
    styles: labelled.styles(),
    quads: labelled.quads(),
    paths: labelled.paths(),
    fonts: labelled.fonts(),
    glyphs: labelled.glyphs(),
    bitmaps: labelled.bitmaps(),
    labelIcons: labelled.labelIcons(),
    icons: labelled.icons(),
  };

  labelled.free();

  return read;
};
