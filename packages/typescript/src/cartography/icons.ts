/**
 * Icons for the symbol layers: the images of a style's sprite (MapLibre's sprite format: a JSON index and a PNG sheet,
 * `@2x` on high-density screens, one sprite or several with their ids) and the application's own (`map.addImage`),
 * packed on first use by the engine into the map's RGBA icon atlas (premultiplied: no dark fringe where it is scaled).
 * An icon is laid out around its label by the engine (`isard_graphic_engine::scene::text::layout_icon`).
 */

import { request } from '../util/fetch.ts';
import { isNumbers, isRecord } from '../util/guards.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** An image of a sprite's index: its place in the sheet (pixels) and how it is drawn */
export interface SpriteIcon {
  x: number;
  y: number;
  width: number;
  height: number;
  /** Image pixels per CSS pixel (default 1; 2 in an `@2x` sheet) */
  pixelRatio?: number;
  /** A signed distance field in alpha, drawn in the icon color */
  sdf?: boolean;
  /** Columns and rows that stretch when the icon is fitted to its text (image pixels): the others keep their size */
  stretchX?: [number, number][];
  stretchY?: [number, number][];
  /** Where the text goes when the icon is fitted to it: left, top, right, bottom (image pixels) */
  content?: [number, number, number, number];
}

export type SpriteIndex = Record<string, SpriteIcon>;

const isPairs = (value: unknown): value is [number, number][] =>
  Array.isArray(value) && value.every((pair) => isNumbers(pair) && pair.length === 2);

/** An icon of a sprite index: its place, and what is drawn from the rest */
const isSpriteIcon = (value: unknown): value is SpriteIcon =>
  isRecord(value) &&
  [value.x, value.y, value.width, value.height].every((v) => typeof v === 'number') &&
  (value.pixelRatio === undefined || typeof value.pixelRatio === 'number') &&
  (value.sdf === undefined || typeof value.sdf === 'boolean') &&
  (value.stretchX === undefined || isPairs(value.stretchX)) &&
  (value.stretchY === undefined || isPairs(value.stretchY)) &&
  (value.content === undefined || (isNumbers(value.content) && value.content.length === 4));

/** RGBA pixels, straight alpha, row after row */
export interface Pixels {
  width: number;
  height: number;
  data: Uint8Array | Uint8ClampedArray;
}

/** How an image of the application is drawn (`map.addImage`): `SpriteIcon` without its place */
export type ImageOptions = Omit<SpriteIcon, 'x' | 'y' | 'width' | 'height'>;

/** An icon in the atlas: its place (texels) and how it is drawn */
export interface Icon {
  x: number;
  y: number;
  width: number;
  height: number;
  pixelRatio: number;
  sdf: boolean;
  stretchX: [number, number][] | undefined;
  stretchY: [number, number][] | undefined;
  content: [number, number, number, number] | undefined;
}

/** A sprite of a style: its id (`default`: its images keep their names, else `id:name`) and its URL without
 * extension */
export interface SpriteSource {
  id: string;
  url: string;
}

/** The sprites of a style's `sprite`: one URL, or several with their ids (MapLibre's style specification) */
export const spriteSources = (sprite: string | readonly SpriteSource[] | undefined): SpriteSource[] => {
  if (typeof sprite === 'string') return sprite ? [{ id: 'default', url: sprite }] : [];

  return Array.isArray(sprite) ? sprite.filter((s) => typeof s?.url === 'string' && typeof s.id === 'string') : [];
};

/** The name of an image of a sprite in the style: its own in the `default` sprite, `id:name` in another */
export const spriteName = (id: string, name: string): string => {
  return id === 'default' ? name : `${id}:${name}`;
};

/** The URL of a sprite's index or sheet: `.json` or `.png`, `@2x` before it for high-density screens, before the
 * query of the URL if it has one */
export const spriteFile = (url: string, extension: 'json' | 'png', ratio: number): string => {
  const suffix = `${ratio > 1 ? '@2x' : ''}.${extension}`;
  const query = url.search(/[?#]/);

  return query < 0 ? `${url}${suffix}` : `${url.slice(0, query)}${suffix}${url.slice(query)}`;
};

/** A sprite loaded: its images by name (with the sprite's prefix) and its sheet */
export interface LoadedSprite {
  icons: SpriteIndex;
  image: ImageBitmap;
}

/** Loads a style's sprites (`@2x` above a device pixel ratio of 1, the 1x ones if a server has none); the sprites
 * that fail are left out */
export const loadSprites = async (
  sprite: string | readonly SpriteSource[] | undefined,
  ratio = typeof devicePixelRatio === 'number' ? devicePixelRatio : 1,
): Promise<LoadedSprite[]> => {
  const one = async ({ id, url }: SpriteSource, r: number): Promise<LoadedSprite | undefined> => {
    const [json, png] = await Promise.all([request(spriteFile(url, 'json', r)), request(spriteFile(url, 'png', r))]);

    if (!json.ok || !png.ok) return r > 1 ? one({ id, url }, 1) : undefined;

    const index: unknown = await json.json();

    if (!isRecord(index)) return r > 1 ? one({ id, url }, 1) : undefined;

    const icons: SpriteIndex = Object.fromEntries(
      Object.entries(index).flatMap(([name, icon]) => (isSpriteIcon(icon) ? [[spriteName(id, name), icon]] : [])),
    );

    return { icons, image: await createImageBitmap(await png.blob()) };
  };
  const loaded = await Promise.all(spriteSources(sprite).map((s) => one(s, ratio).catch(() => undefined)));

  return loaded.filter((s): s is LoadedSprite => s !== undefined);
};

/** The pixels of an image (read back through a canvas) */
export const readPixels = (image: CanvasImageSource & { width: number; height: number }): Pixels | undefined => {
  const { width, height } = image;

  if (!(width > 0 && height > 0)) return undefined;

  const g =
    typeof OffscreenCanvas === 'function'
      ? new OffscreenCanvas(width, height).getContext('2d')
      : Object.assign(document.createElement('canvas'), { width, height }).getContext('2d');

  if (!g) return undefined;
  g.drawImage(image, 0, 0);

  return g.getImageData(0, 0, width, height);
};

/** Where an icon's pixels are: a region of an image, read when first packed */
interface IconSource {
  pixels: () => Pixels | undefined;
  x: number;
  y: number;
  width: number;
  height: number;
  options: ImageOptions;
}

/** The icons of a map: the images of the application and of the sprites, each given to the engine on first use, which
 * packs it into the map's icon atlas (`isard_graphic_engine::renderer::glyph_atlas`) and says where */
export class Icons {
  private readonly sources = new Map<string, IconSource>();
  /** Icons packed, null for those that cannot be (no pixels, the atlas full) */
  private readonly packed = new Map<string, Icon | null>();
  /** The atlas said once that it is full */
  private full = false;
  /** Bumped each time icons are added or removed: labels laid out without some of theirs are laid out again */
  version = 0;

  /** `engine`: the map's engine of the moment */
  constructor(private readonly engine: () => Engine) {}

  /** An image of the application under `name` (another image of that name is replaced) */
  add(name: string, pixels: Pixels, options: ImageOptions = {}): void {
    this.define(name, { pixels: () => pixels, x: 0, y: 0, width: pixels.width, height: pixels.height, options });
  }

  /** The images of a sprite's index, `prefix` before their names, their pixels read from the sheet on first use */
  addSprite(prefix: string, index: SpriteIndex, sheet: () => Pixels | undefined): void {
    let pixels: Pixels | undefined;
    let read = false;
    const once = () => {
      if (!read) {
        read = true;
        pixels = sheet();
      }

      return pixels;
    };

    Object.entries(index).forEach(([name, icon]) => {
      if (!icon || typeof icon !== 'object') return;

      const { x, y, width, height, ...options } = icon;

      this.define(`${prefix}${name}`, { pixels: once, x, y, width, height, options }, false);
    });
    this.version += 1;
  }

  private define(name: string, source: IconSource, bump = true): void {
    this.sources.set(name, source);
    // Packed again on its next use (its old place stays taken)
    this.packed.delete(name);
    if (bump) this.version += 1;
  }

  has(name: string): boolean {
    return this.sources.has(name);
  }

  /** Forgets an image, or every image whose name starts with `prefix` (a sprite's) */
  remove(name: string, prefix = false): void {
    [...this.sources.keys()]
      .filter((key) => (prefix ? key.startsWith(name) : key === name))
      .forEach((key) => {
        this.sources.delete(key);
        this.packed.delete(key);
      });
    this.version += 1;
  }

  /** The icon of this name, packed into the atlas on first use; undefined if there is none */
  get(name: string): Icon | undefined {
    const hit = this.packed.get(name);

    if (hit !== undefined) return hit ?? undefined;

    const source = this.sources.get(name);

    if (!source) return undefined;

    const icon = this.pack(source);

    // No engine at the moment (after a GPU loss): packed on its next use
    if (icon !== false) this.packed.set(name, icon ?? null);

    return icon || undefined;
  }

  /** Gives an icon's pixels to the engine; undefined when it has no place (no pixels, the atlas full), false when the
   * map has no engine at the moment */
  private pack(source: IconSource): Icon | undefined | false {
    const pixels = source.pixels();
    const { x, y, width: w, height: h } = source;

    if (!pixels || !(w > 0 && h > 0) || x < 0 || y < 0 || x + w > pixels.width || y + h > pixels.height) {
      return undefined;
    }

    // Its rows out of the sheet
    const rgba = new Uint8Array(w * h * 4);

    for (let row = 0; row < h; row += 1) {
      const from = ((y + row) * pixels.width + x) * 4;

      rgba.set(pixels.data.subarray(from, from + w * 4), row * w * 4);
    }

    // Undefined from the stand-in engine between a GPU loss and the next
    const place: Uint32Array | undefined = this.engine().addIcon(w, h, rgba);

    if (!place) return false;

    const [px, py] = place;

    if (px === undefined || py === undefined) {
      if (!this.full) console.warn('isard: the icon atlas is full');
      this.full = true;

      return undefined;
    }

    const { pixelRatio, sdf, stretchX, stretchY, content } = source.options;

    return {
      x: px,
      y: py,
      width: w,
      height: h,
      pixelRatio: pixelRatio && pixelRatio > 0 ? pixelRatio : 1,
      sdf: sdf === true,
      stretchX: Array.isArray(stretchX) ? stretchX : undefined,
      stretchY: Array.isArray(stretchY) ? stretchY : undefined,
      content: Array.isArray(content) && content.length === 4 ? content : undefined,
    };
  }
}
