/**
 * Icons for the symbol layers. The application's own images (`map.addImage`) are packed on first use by the engine
 * into the map's RGBA icon atlas (premultiplied: no dark fringe where it is scaled). A style's sprites (MapLibre's
 * sprite format: a JSON index and a PNG sheet, `@2x` on high-density screens, one sprite or several with their ids)
 * are loaded by the engine, only their sheets decoded here, by the browser; the engine cuts their images into the same
 * atlas (`isard_layers::maplibre_style::sprites`). An icon is laid out around its label by the engine
 * (`isard_graphic_engine::scene::text::layout_icon`).
 */

import type { ImageOptions } from '../generated/types.ts';
import type { DecodeSheet, Engine, LoadedVectorStyle } from '../generated/wasm/isard_webgpu.js';

/** RGBA pixels, straight alpha, row after row */
export interface Pixels {
  width: number;
  height: number;
  data: Uint8Array | Uint8ClampedArray;
}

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

/** The sheet of a style's sprite (its PNG file) decoded by the browser, off the main thread, and its pixels read back;
 * undefined without a canvas to read them. The pixels are a view of the canvas's: the engine copies them once */
export const decodeSheet: DecodeSheet = async (png) => {
  const image = await createImageBitmap(new Blob([png]));
  const pixels = readPixels(image);

  image.close();
  if (!pixels) return undefined;

  const { width, height, data } = pixels;

  return { width, height, data: new Uint8Array(data.buffer, data.byteOffset, data.byteLength) };
};

/** The icons of a map. The application's images are each given to the engine on first use, which packs it into the
 * map's icon atlas (`isard_graphic_engine::renderer::glyph_atlas`) and says where. The place of an image replaced or
 * removed goes back to the atlas once no label draws it (`hold`, `letGo`), before the next image is packed. The vector
 * basemaps' sprites are given whole to every engine of the map (`attach`), which cuts their images itself */
export class Icons {
  private readonly images = new Map<string, { pixels: Pixels; options: ImageOptions }>();
  /** Images packed, null for those that cannot be (no pixels, the atlas full) */
  private readonly packed = new Map<string, Icon | null>();
  /** The names of the images the atlas had no room for, packed again at their next use once a place is given back */
  private readonly refused = new Set<string>();
  /** How many symbol layers' labels draw each icon */
  private readonly holders = new Map<Icon, number>();
  /** The icons whose image was replaced or removed while labels draw them */
  private readonly outdated = new Set<Icon>();
  /** The icons nothing draws any more, whose places go back to the atlas before the next image is packed */
  private unused: Icon[] = [];
  /** The vector basemaps' styles whose sprites are among the icons, by the prefix before their images' names */
  private readonly sprites = new Map<string, LoadedVectorStyle>();
  /** Whether the map has had an engine (`attach`): before, the sprites wait for it */
  private attached = false;
  /** The atlas said once that it is full */
  private full = false;

  /** `engine`: the map's engine of the moment */
  constructor(private readonly engine: () => Engine) {}

  /** The map has a new engine: the sprites given so far go to it (those the engine before handed over with its
   * atlases keep their places there) */
  attach(engine: Engine): void {
    this.attached = true;
    this.sprites.forEach((style, prefix) => {
      engine.addSprites(prefix, style);
    });
  }

  /** The sprites `style` has loaded, `prefix` before their images' names: given to the engine, now or once the map has
   * one, in place of those given before under this prefix. `style` is not freed before `removeSprites` */
  addSprites(prefix: string, style: LoadedVectorStyle): void {
    this.sprites.set(prefix, style);
    if (this.attached) this.engine().addSprites(prefix, style);
  }

  /** Forgets the sprites added under `prefix` (their basemap removed) */
  removeSprites(prefix: string): void {
    this.sprites.delete(prefix);
    this.engine().removeSprites(prefix);
  }

  /** An image of the application under `name` (another image of that name is replaced) */
  add(name: string, pixels: Pixels, options: ImageOptions = {}): void {
    this.images.set(name, { pixels, options });
    // Packed again on its next use
    this.unpack(name);
  }

  has(name: string): boolean {
    return this.images.has(name);
  }

  /** Forgets an image */
  remove(name: string): void {
    this.images.delete(name);
    this.unpack(name);
  }

  /** `icon` is drawn by the labels a symbol layer makes: its place stays its own until `letGo`, even if its image is
   * replaced or removed meanwhile */
  hold(icon: Icon): void {
    this.holders.set(icon, (this.holders.get(icon) ?? 0) + 1);
  }

  /** The labels that held `icon` are replaced or gone */
  letGo(icon: Icon): void {
    const left = (this.holders.get(icon) ?? 0) - 1;

    if (left > 0) {
      this.holders.set(icon, left);

      return;
    }
    this.holders.delete(icon);
    if (this.outdated.delete(icon)) this.giveBack(icon);
  }

  /** Forgets where the image `name` was packed, its place given back once no label draws it */
  private unpack(name: string): void {
    const icon = this.packed.get(name);

    this.packed.delete(name);
    if (!icon) return;
    if (this.holders.has(icon)) this.outdated.add(icon);
    else this.giveBack(icon);
  }

  private giveBack(icon: Icon): void {
    this.unused.push(icon);
    this.refused.forEach((name) => {
      this.packed.delete(name);
    });
    this.refused.clear();
  }

  /** Gives the unused icons' places back to the engine's atlas; they wait for the next engine after a GPU loss (the
   * stand-in answers nothing) */
  private freePlaces(engine: Engine): void {
    this.unused = this.unused.filter(({ x, y, width, height }) => {
      const freed: boolean | undefined = engine.removeIcon(x, y, width, height);

      return freed === undefined;
    });
  }

  /** The image of this name, packed into the atlas on first use; undefined if there is none */
  get(name: string): Icon | undefined {
    const hit = this.packed.get(name);

    if (hit !== undefined) return hit ?? undefined;

    const image = this.images.get(name);

    if (!image) return undefined;

    const icon = this.pack(name, image.pixels, image.options);

    // No engine at the moment (after a GPU loss): packed on its next use
    if (icon !== false) this.packed.set(name, icon ?? null);

    return icon || undefined;
  }

  /** Gives an image's pixels to the engine; undefined when it has no place (no pixels, the atlas full), false when the
   * map has no engine at the moment */
  private pack(name: string, pixels: Pixels, options: ImageOptions): Icon | undefined | false {
    const { width, height } = pixels;

    if (!(width > 0 && height > 0)) return undefined;
    if (pixels.data.length < width * height * 4) {
      console.warn(`isard: an image of ${width} × ${height} has ${pixels.data.length} bytes, not 4 a pixel: not drawn`);

      return undefined;
    }

    const rgba = new Uint8Array(pixels.data.buffer, pixels.data.byteOffset, width * height * 4);
    const engine = this.engine();

    if (this.unused.length > 0) this.freePlaces(engine);

    // Undefined from the stand-in engine between a GPU loss and the next
    const place: Uint32Array | undefined = engine.addIcon(width, height, rgba);

    if (!place) return false;

    const [x, y] = place;

    if (x === undefined || y === undefined) {
      if (!this.full) console.warn('isard: the icon atlas is full');
      this.full = true;
      this.refused.add(name);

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
