/**
 * The files isard loads from third-party hosts by default, gathered into one folder for a closed network
 * (`npx isard-assets <folder> --base <url>`): the Draco and Basis decoders, web-ifc, the labels' fonts, the vector
 * styles with their sprites and fonts, the styles rewritten to take them from the folder. Its sources (the vector
 * tiles themselves) are left as they are: a closed network serves its own. What to give the map is returned.
 */

import { isStyle, type Style } from '../basemap/vectorstyle.ts';
import { OPENFREEMAP_STYLES, PLAN_STYLES, styleFonts } from '../basemap/vectortiles/style.ts';
import { WEB_IFC } from '../data/ifc.ts';
import { DEFAULT_DECODERS } from '../decoding/decoders.ts';
import { DEFAULT_FONT, GLYPHS_URL } from '../layers/glyphs.ts';

/** What can be gathered */
export type AssetPart = 'decoders' | 'ifc' | 'fonts' | 'styles';

export const ASSET_PARTS: readonly AssetPart[] = ['decoders', 'ifc', 'fonts', 'styles'];

export interface SelfHostOptions {
  /** The URL the folder will be served at (ending with `/`): written into the styles, given in the options */
  base: string;
  /** What to gather (default all) */
  parts?: readonly AssetPart[];
  /** The last character of the fonts' ranges fetched (default 65535: every range; 0x24f: Latin only) */
  lastCode?: number;
  /** A file's bytes, undefined where its server has none (404) */
  get: (url: string) => Promise<Uint8Array | undefined>;
  /** Writes a file of the folder (a path relative to it) */
  write: (path: string, bytes: Uint8Array) => Promise<void>;
  /** Progress, a line at a time */
  log?: (line: string) => void;
}

/** What to give the map for the folder: the decoders' folders, the fonts, web-ifc's folder, the styles' URLs */
export interface SelfHosted {
  decoders?: { draco: string; basis: string };
  glyphs?: string;
  webIfc?: string;
  styles?: Record<string, string>;
}

/** The decoders' files, by folder */
const DECODER_FILES = {
  draco: ['draco_wasm_wrapper_gltf.js', 'draco_decoder_gltf.wasm', 'draco_wasm_wrapper.js', 'draco_decoder.wasm'],
  basis: ['basis_transcoder.js', 'basis_transcoder.wasm'],
} as const;

/** web-ifc's files, as its worker loads them */
const IFC_FILES = ['web-ifc-api.js', 'web-ifc.wasm'];

/** The fonts of the symbol layers that name none (OpenFreeMap's, the default `glyphs`) */
const LABEL_FONTS = [DEFAULT_FONT, 'Noto Sans Bold', 'Noto Sans Italic'];

/** Files fetched at once */
const PARALLEL = 8;

/** `items` done by `task`, `PARALLEL` at a time */
const pooled = async <T>(items: readonly T[], task: (item: T) => Promise<void>): Promise<void> => {
  const queue = [...items];
  const worker = async (): Promise<void> => {
    for (let item = queue.shift(); item !== undefined; item = queue.shift()) await task(item);
  };

  await Promise.all(Array.from({ length: PARALLEL }, worker));
};

/** A text file's JSON */
const json = (bytes: Uint8Array): unknown => JSON.parse(new TextDecoder().decode(bytes));

/** The glyph ranges up to `lastCode`: `0-255`, `256-511`… */
const ranges = (lastCode: number): string[] =>
  Array.from({ length: Math.floor(lastCode / 256) + 1 }, (_, i) => `${i * 256}-${i * 256 + 255}`);

/**
 * Gathers the files into the folder (`write`), each fetched once (`get`); returns what to give the map. A file its
 * server does not have (a font's empty range, a sprite without `@2x`) is left out; one the folder needs fails
 */
export const selfHost = async (options: SelfHostOptions): Promise<SelfHosted> => {
  const { base, parts = ASSET_PARTS, lastCode = 0xffff, get, write, log = () => undefined } = options;
  const out: SelfHosted = {};
  const required = async (url: string): Promise<Uint8Array> => {
    const bytes = await get(url);

    if (!bytes) throw new Error(`isard-assets: ${url}: not found`);

    return bytes;
  };
  const copy = async (url: string, path: string): Promise<void> => write(path, await required(url));

  if (parts.includes('decoders')) {
    await Promise.all(
      (['draco', 'basis'] as const).flatMap((kind) =>
        DECODER_FILES[kind].map((file) => copy(`${DEFAULT_DECODERS[kind]}${file}`, `${kind}/${file}`)),
      ),
    );
    out.decoders = { draco: `${base}draco/`, basis: `${base}basis/` };
    log('decoders: Draco, Basis');
  }
  if (parts.includes('ifc')) {
    await Promise.all(IFC_FILES.map((file) => copy(`${WEB_IFC}${file}`, `web-ifc/${file}`)));
    out.webIfc = `${base}web-ifc/`;
    log('web-ifc');
  }

  /** The fonts to fetch, each from the glyphs of its style (or the default) */
  const fonts = new Map<string, string>();
  const styles = new Map<string, Style>();

  if (parts.includes('fonts')) {
    LABEL_FONTS.forEach((font) => {
      fonts.set(font, GLYPHS_URL);
    });
    out.glyphs = `${base}fonts/{fontstack}/{range}.pbf`;
  }
  if (parts.includes('styles')) {
    const named = Object.entries({ ...OPENFREEMAP_STYLES, ...PLAN_STYLES });

    await Promise.all(
      named.map(async ([name, url]) => {
        const style = json(await required(url));

        if (!isStyle(style)) throw new Error(`isard-assets: ${url}: not a MapLibre style`);
        styles.set(name, style);
        if (style.glyphs) {
          const glyphs = style.glyphs;

          styleFonts(style).forEach((font) => {
            if (!fonts.has(font)) fonts.set(font, glyphs);
          });
        }
      }),
    );
  }
  if (fonts.size > 0) {
    const files = [...fonts].flatMap(([font, url]) => ranges(lastCode).map((range) => ({ font, url, range })));

    await pooled(files, async ({ font, url, range }) => {
      const bytes = await get(url.replace('{fontstack}', encodeURIComponent(font)).replace('{range}', range));

      if (bytes) await write(`fonts/${font}/${range}.pbf`, bytes);
    });
    log(`fonts: ${[...fonts.keys()].join(', ')}`);
  }
  if (styles.size > 0) {
    out.styles = {};
    for (const [name, style] of styles) {
      const sprites = typeof style.sprite === 'string' ? [{ id: 'default', url: style.sprite }] : (style.sprite ?? []);
      const sprite = await Promise.all(
        sprites.map(async ({ id, url }) => {
          await Promise.all(
            ['.json', '.png', '@2x.json', '@2x.png'].map(async (suffix) => {
              const bytes = await get(`${url}${suffix}`);

              if (bytes) await write(`sprites/${name}/${id}${suffix}`, bytes);
            }),
          );

          return { id, url: `${base}sprites/${name}/${id}` };
        }),
      );
      /** The sprite as the style gives it: one URL, or several with their ids */
      const localSprite = typeof style.sprite === 'string' ? sprite[0]?.url : sprite;
      const local: Style = {
        ...style,
        ...(style.glyphs ? { glyphs: `${base}fonts/{fontstack}/{range}.pbf` } : {}),
        ...(style.sprite && localSprite ? { sprite: localSprite } : {}),
      };

      await write(`styles/${name}.json`, new TextEncoder().encode(JSON.stringify(local)));
      out.styles[name] = `${base}styles/${name}.json`;
    }
    log(`styles: ${Object.keys(out.styles).join(', ')} (their sources left as they are)`);
  }

  return out;
};

/** The command's arguments: the folder, `--base <url>`, `--only <parts>`, `--last-code <n>` */
export const parseArguments = (
  args: readonly string[],
): { folder: string; base: string; parts: AssetPart[]; lastCode: number } => {
  const value = (flag: string): string | undefined => {
    const at = args.indexOf(flag);

    return at < 0 ? undefined : args[at + 1];
  };
  const flags = new Set(['--base', '--only', '--last-code']);
  const folder = args.find((arg, i) => !arg.startsWith('--') && !flags.has(args[i - 1] ?? ''));
  const base = value('--base');

  if (!folder || !base) {
    throw new Error(
      'usage: isard-assets <folder> --base <the URL it is served at> [--only decoders,ifc,fonts,styles] [--last-code 0x24f]',
    );
  }

  const only = value('--only')?.split(',');
  const parts = only ? ASSET_PARTS.filter((part) => only.includes(part)) : [...ASSET_PARTS];

  return {
    folder,
    base: base.endsWith('/') ? base : `${base}/`,
    parts,
    lastCode: Number(value('--last-code') ?? 0xffff),
  };
};
