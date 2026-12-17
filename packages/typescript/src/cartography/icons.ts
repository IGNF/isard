/**
 * Icons for the symbol layers. The application's own images (`map.addImage`) are packed on first use by the engine
 * into the map's RGBA icon atlas (premultiplied: no dark fringe where it is scaled). A style's sprites (MapLibre's
 * sprite format: a JSON index and a PNG sheet, `@2x` on high-density screens, one sprite or several with their ids)
 * are fetched and their sheets decoded here, then given whole to the engine, which reads their index and cuts their
 * images into the same atlas (`isard_layers::maplibre_style::sprites`). An icon is laid out around its label by the engine
 * (`isard_graphic_engine::scene::text::layout_icon`).
 */

import { request } from '../util/fetch.ts';
import { isRecord } from '../util/guards.ts';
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

/** The URL of a sprite's index or sheet: `.json` or `.png`, `@2x` before it for high-density screens, before the
 * query of the URL if it has one */
export const spriteFile = (url: string, extension: 'json' | 'png', ratio: number): string => {
  const suffix = `${ratio > 1 ? '@2x' : ''}.${extension}`;
  const query = url.search(/[?#]/);

  return query < 0 ? `${url}${suffix}` : `${url.slice(0, query)}${suffix}${url.slice(query)}`;
};

/** A sprite loaded: its id in the style, its index as the server gave it (read by the engine and the workers, not
 * here) and its sheet */
export interface LoadedSprite {
  id: string;
  index: Record<string, unknown>;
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

    return { id, index, image: await createImageBitmap(await png.blob()) };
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

/** A sprite among the map's icons: `prefix` before its images' names (its basemap's) */
interface MapSprite extends LoadedSprite {
  prefix: string;
}

/** The icons of a map. The application's images are each given to the engine on first use, which packs it into the
 * map's icon atlas (`isard_graphic_engine::renderer::glyph_atlas`) and says where. The vector basemaps' sprites are
 * given whole to every engine of the map (`attach`), which cuts their images itself */
export class Icons {
  private readonly images = new Map<string, { pixels: Pixels; options: ImageOptions }>();
  /** Images packed, null for those that cannot be (no pixels, the atlas full) */
  private readonly packed = new Map<string, Icon | null>();
  private readonly sprites: MapSprite[] = [];
  /** Whether the map has had an engine (`attach`): before, the sprites wait for it */
  private attached = false;
  /** The atlas said once that it is full */
  private full = false;
  /** Bumped each time images are added or removed: labels laid out without some of theirs are laid out again */
  version = 0;

  /** `engine`: the map's engine of the moment */
  constructor(private readonly engine: () => Engine) {}

  /** The map has a new engine: the sprites given so far go to it (those the engine before handed over with its
   * atlases keep their places there) */
  attach(engine: Engine): void {
    this.attached = true;
    this.sprites.forEach((sprite) => {
      sendSprite(engine, sprite);
    });
  }

  /** A sprite of a vector basemap, `prefix` before its images' names: given to the engine, now or once the map has
   * one */
  addSprite(prefix: string, sprite: LoadedSprite): void {
    const added = { prefix, ...sprite };

    this.sprites.push(added);
    if (this.attached) sendSprite(this.engine(), added);
  }

  /** Forgets the sprites added under `prefix` (their basemap removed) */
  removeSprites(prefix: string): void {
    const kept = this.sprites.filter((sprite) => sprite.prefix !== prefix);

    this.sprites.length = 0;
    this.sprites.push(...kept);
    this.engine().removeSprites(prefix);
  }

  /** An image of the application under `name` (another image of that name is replaced) */
  add(name: string, pixels: Pixels, options: ImageOptions = {}): void {
    this.images.set(name, { pixels, options });
    // Packed again on its next use (its old place stays taken)
    this.packed.delete(name);
    this.version += 1;
  }

  has(name: string): boolean {
    return this.images.has(name);
  }

  /** Forgets an image */
  remove(name: string): void {
    this.images.delete(name);
    this.packed.delete(name);
    this.version += 1;
  }

  /** The image of this name, packed into the atlas on first use; undefined if there is none */
  get(name: string): Icon | undefined {
    const hit = this.packed.get(name);

    if (hit !== undefined) return hit ?? undefined;

    const image = this.images.get(name);

    if (!image) return undefined;

    const icon = this.pack(image.pixels, image.options);

    // No engine at the moment (after a GPU loss): packed on its next use
    if (icon !== false) this.packed.set(name, icon ?? null);

    return icon || undefined;
  }

  /** Gives an image's pixels to the engine; undefined when it has no place (no pixels, the atlas full), false when the
   * map has no engine at the moment */
  private pack(pixels: Pixels, options: ImageOptions): Icon | undefined | false {
    const { width, height } = pixels;

    if (!(width > 0 && height > 0) || pixels.data.length < width * height * 4) return undefined;

    const rgba = new Uint8Array(pixels.data.buffer, pixels.data.byteOffset, width * height * 4);
    // Undefined from the stand-in engine between a GPU loss and the next
    const place: Uint32Array | undefined = this.engine().addIcon(width, height, rgba);

    if (!place) return false;

    const [x, y] = place;

    if (x === undefined || y === undefined) {
      if (!this.full) console.warn('isard: the icon atlas is full');
      this.full = true;

      return undefined;
    }

    const { pixelRatio, sdf, stretchX, stretchY, content } = options;

    return {
      x,
      y,
      width,
      height,
      pixelRatio: pixelRatio && pixelRatio > 0 ? pixelRatio : 1,
      sdf: sdf === true,
      stretchX: Array.isArray(stretchX) ? stretchX : undefined,
      stretchY: Array.isArray(stretchY) ? stretchY : undefined,
      content: Array.isArray(content) && content.length === 4 ? content : undefined,
    };
  }
}

/** Gives a sprite to an engine: its index as JSON and its sheet's pixels, which the engine reads and cuts */
const sendSprite = (engine: Engine, { prefix, id, index, image }: MapSprite): void => {
  const pixels = readPixels(image);

  if (!pixels) return;

  const rgba = new Uint8Array(pixels.data.buffer, pixels.data.byteOffset, pixels.data.byteLength);

  engine.addSprite(prefix, id, JSON.stringify(index), pixels.width, pixels.height, rgba);
};
