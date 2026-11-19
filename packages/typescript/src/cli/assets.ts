/**
 * The files isard loads from third-party hosts by default, gathered into one folder for a closed network
 * (`npx isard-assets <folder> --base <url>`): the Draco and Basis decoders, web-ifc, the labels' fonts, the vector
 * styles with their sprites and fonts, the styles rewritten to take them from the folder. Its sources (the vector
 * tiles themselves) are left as they are: a closed network serves its own. What to give the map is returned.
 */

import { DEFAULT_FONT, GLYPHS_URL } from '../cartography/glyphs.ts';
import { spriteFile } from '../cartography/icons.ts';
import { OPENFREEMAP_STYLES, PLAN_STYLES, styleFonts } from '../cartography/vectortiles/style.ts';
import { WEB_IFC } from '../city/ifc.ts';
import { DEFAULT_DECODERS } from '../decoding/decoders.ts';
import { isStyle, type Style } from '../style/vectorstyle.ts';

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

/** The decoders, by their folder */
const DECODER_KINDS: (keyof typeof DECODER_FILES)[] = ['draco', 'basis'];

/** web-ifc's files, as its worker loads them */
const IFC_FILES = ['web-ifc-api.js', 'web-ifc.wasm'];

/** The fonts of the symbol layers that name none (OpenFreeMap's, the default `glyphs`) */
const LABEL_FONTS = [DEFAULT_FONT, 'Noto Sans Bold', 'Noto Sans Italic'];

/** The last character of the fonts' ranges fetched by default: every range */
const LAST_CODE = 0xffff;

/** A sprite's files: their extension and pixel ratio (`spriteFile`), and their suffix in the folder; its image and
 * its index first */
const SPRITE_FILES: [extension: 'json' | 'png', ratio: number, suffix: string][] = [
  ['json', 1, '.json'],
  ['png', 1, '.png'],
  ['json', 2, '@2x.json'],
  ['png', 2, '@2x.png'],
];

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
  const { base, parts = ASSET_PARTS, lastCode = LAST_CODE, get, write, log = () => undefined } = options;
  /** The folder's fonts, as `glyphs` and the styles take them */
  const glyphs = `${base}fonts/{fontstack}/{range}.pbf`;
  const out: SelfHosted = {};
  const required = async (url: string): Promise<Uint8Array> => {
    const bytes = await get(url);

    if (!bytes) throw new Error(`isard-assets: ${url}: not found`);

    return bytes;
  };
  const copy = async (url: string, path: string): Promise<void> => write(path, await required(url));

  if (parts.includes('decoders')) {
    await Promise.all(
      DECODER_KINDS.flatMap((kind) =>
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
  const fonts = new Map<string, string>(parts.includes('fonts') ? LABEL_FONTS.map((font) => [font, GLYPHS_URL]) : []);
  const styles = parts.includes('styles')
    ? await Promise.all(
        Object.entries({ ...OPENFREEMAP_STYLES, ...PLAN_STYLES }).map(async ([name, url]) => {
          const style = json(await required(url));

          if (!isStyle(style)) throw new Error(`isard-assets: ${url}: not a MapLibre style`);

          return [name, style] as const;
        }),
      )
    : [];

  if (parts.includes('fonts')) out.glyphs = glyphs;
  styles.forEach(([, style]) => {
    const from = style.glyphs;

    if (!from) return;
    styleFonts(style)
      .filter((font) => !fonts.has(font))
      .forEach((font) => {
        fonts.set(font, from);
      });
  });
  if (fonts.size > 0) {
    const files = [...fonts].flatMap(([font, url]) => ranges(lastCode).map((range) => ({ font, url, range })));

    await pooled(files, async ({ font, url, range }) => {
      const bytes = await get(url.replace('{fontstack}', encodeURIComponent(font)).replace('{range}', range));

      if (bytes) await write(`fonts/${font}/${range}.pbf`, bytes);
    });
    log(`fonts: ${[...fonts.keys()].join(', ')}`);
  }

  /** A style taking its fonts and sprites from the folder; a sprite its server does not have kept as it is */
  const localStyle = async (name: string, style: Style): Promise<Style> => {
    const sprites = typeof style.sprite === 'string' ? [{ id: 'default', url: style.sprite }] : (style.sprite ?? []);
    const sprite = await Promise.all(
      sprites.map(async ({ id, url }) => {
        const found = await Promise.all(
          SPRITE_FILES.map(async ([extension, ratio, suffix]) => {
            const bytes = await get(spriteFile(url, extension, ratio));

            if (bytes) await write(`sprites/${name}/${id}${suffix}`, bytes);

            return bytes !== undefined;
          }),
        );

        // Its image and its index at least: else the folder has none, the style keeps the server's
        return { id, url: found[0] && found[1] ? `${base}sprites/${name}/${id}` : url };
      }),
    );

    return {
      ...style,
      ...(style.glyphs ? { glyphs } : {}),
      ...(typeof style.sprite === 'string' && sprite[0] ? { sprite: sprite[0].url } : {}),
      ...(Array.isArray(style.sprite) ? { sprite } : {}),
    };
  };

  if (styles.length > 0) {
    const written = await Promise.all(
      styles.map(async ([name, style]) => {
        await write(`styles/${name}.json`, new TextEncoder().encode(JSON.stringify(await localStyle(name, style))));

        return [name, `${base}styles/${name}.json`] as const;
      }),
    );

    out.styles = Object.fromEntries(written);
    log(`styles: ${Object.keys(out.styles).join(', ')} (their sources left as they are)`);
  }

  return out;
};

/** The usage of the command */
const USAGE =
  'usage: isard-assets <folder> --base <the URL it is served at> [--only decoders,ifc,fonts,styles] [--last-code 0x24f]';

/** The command's arguments: the folder, `--base <url>`, `--only <parts>`, `--last-code <n>` (each also `--flag=value`);
 * the usage thrown for anything else */
export const parseArguments = (
  args: readonly string[],
): { folder: string; base: string; parts: AssetPart[]; lastCode: number } => {
  // `--flag=value` as `--flag value`
  const words = args.flatMap((arg) =>
    /^--[a-z-]+=/.test(arg) ? [arg.slice(0, arg.indexOf('=')), arg.slice(arg.indexOf('=') + 1)] : [arg],
  );
  const value = (flag: string): string | undefined => {
    const at = words.indexOf(flag);

    return at < 0 ? undefined : words[at + 1];
  };
  const flags = new Set(['--base', '--only', '--last-code']);
  const folder = words.find((arg, i) => !arg.startsWith('--') && !flags.has(words[i - 1] ?? ''));
  const base = value('--base');
  const only = value('--only')?.split(',');
  const parts = only ? ASSET_PARTS.filter((part) => only.includes(part)) : [...ASSET_PARTS];
  const lastCode = Number(value('--last-code') ?? LAST_CODE);
  const unknown = words.filter((arg) => arg.startsWith('--') && !flags.has(arg));

  if (!folder || !base || parts.length === 0 || !Number.isInteger(lastCode) || lastCode < 0 || unknown.length > 0) {
    throw new Error(USAGE);
  }

  return { folder, base: base.endsWith('/') ? base : `${base}/`, parts, lastCode };
};
