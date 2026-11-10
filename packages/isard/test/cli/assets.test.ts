import { describe, expect, test } from 'bun:test';
import { parseArguments, selfHost } from '../../src/cli/assets.ts';

const BASE = 'https://maps.example.mil/isard/';

/** A style of `glyphs` and `sprite`, its labels in `font` */
const style = (font: string, glyphs: string, sprite: string) => ({
  version: 8,
  sources: { tiles: { type: 'vector', tiles: ['https://tiles.example.org/{z}/{x}/{y}.pbf'] } },
  layers: [{ id: 'names', type: 'symbol', source: 'tiles', layout: { 'text-font': [font] } }],
  glyphs,
  sprite,
});

/** The internet as `files` gives it (others 404), and the folder written */
const run = async (files: Record<string, unknown>, options: Partial<Parameters<typeof selfHost>[0]> = {}) => {
  const asked: string[] = [];
  const written = new Map<string, string>();
  const hosted = await selfHost({
    base: BASE,
    get: async (url) => {
      asked.push(url);

      const file = files[url];

      if (file === undefined) return undefined;

      return new TextEncoder().encode(typeof file === 'string' ? file : JSON.stringify(file));
    },
    write: async (path, bytes) => {
      written.set(path, new TextDecoder().decode(bytes));
    },
    ...options,
  });

  return { hosted, asked, written };
};

describe('isard-assets', () => {
  test('the decoders and web-ifc copied, what to give the map returned', async () => {
    const files = Object.fromEntries(
      [
        'https://www.gstatic.com/draco/versioned/decoders/1.5.7/draco_wasm_wrapper_gltf.js',
        'https://www.gstatic.com/draco/versioned/decoders/1.5.7/draco_decoder_gltf.wasm',
        'https://www.gstatic.com/draco/versioned/decoders/1.5.7/draco_wasm_wrapper.js',
        'https://www.gstatic.com/draco/versioned/decoders/1.5.7/draco_decoder.wasm',
        'https://cdn.jsdelivr.net/npm/three@0.170.0/examples/jsm/libs/basis/basis_transcoder.js',
        'https://cdn.jsdelivr.net/npm/three@0.170.0/examples/jsm/libs/basis/basis_transcoder.wasm',
        'https://cdn.jsdelivr.net/npm/web-ifc@0.0.78/web-ifc-api.js',
        'https://cdn.jsdelivr.net/npm/web-ifc@0.0.78/web-ifc.wasm',
      ].map((url) => [url, url]),
    );
    const { hosted, written } = await run(files, { parts: ['decoders', 'ifc'] });

    expect(hosted).toEqual({
      decoders: { draco: `${BASE}draco/`, basis: `${BASE}basis/` },
      webIfc: `${BASE}web-ifc/`,
    });
    expect([...written.keys()].sort()).toEqual([
      'basis/basis_transcoder.js',
      'basis/basis_transcoder.wasm',
      'draco/draco_decoder.wasm',
      'draco/draco_decoder_gltf.wasm',
      'draco/draco_wasm_wrapper.js',
      'draco/draco_wasm_wrapper_gltf.js',
      'web-ifc/web-ifc-api.js',
      'web-ifc/web-ifc.wasm',
    ]);
  });

  test('a file the folder needs missing fails', async () => {
    await expect(run({}, { parts: ['ifc'] })).rejects.toThrow('web-ifc-api.js: not found');
  });

  test('the fonts by range, an empty range left out; the styles rewritten to the folder, their sources kept', async () => {
    const ofm = 'https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf';
    const plan = 'https://data.geopf.fr/annexes/ressources/vectorTiles/fonts/{fontstack}/{range}.pbf';
    const font = (url: string, name: string, range: string) =>
      url.replace('{fontstack}', encodeURIComponent(name)).replace('{range}', range);
    const files: Record<string, unknown> = {
      [font(ofm, 'Noto Sans Regular', '0-255')]: 'noto 0',
      [font(ofm, 'Noto Sans Regular', '256-511')]: 'noto 256',
      [font(plan, 'Source Sans Pro Regular', '0-255')]: 'source 0',
      'https://tiles.openfreemap.org/styles/liberty': style(
        'Noto Sans Regular',
        ofm,
        'https://tiles.openfreemap.org/sprites/ofm',
      ),
      'https://tiles.openfreemap.org/sprites/ofm.json': '{}',
      'https://tiles.openfreemap.org/sprites/ofm.png': 'png',
      'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/standard.json': style(
        'Source Sans Pro Regular',
        plan,
        'https://data.geopf.fr/sprite/PlanIgn',
      ),
    };
    ['positron', 'bright', 'dark', 'fiord'].forEach((name) => {
      files[`https://tiles.openfreemap.org/styles/${name}`] = style(
        'Noto Sans Bold',
        ofm,
        'https://tiles.openfreemap.org/sprites/ofm',
      );
    });
    files['https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json'] = style(
      'Source Sans Pro Regular',
      plan,
      'https://data.geopf.fr/sprite/PlanIgn',
    );

    const { hosted, written } = await run(files, { parts: ['fonts', 'styles'], lastCode: 511 });

    expect(hosted.glyphs).toBe(`${BASE}fonts/{fontstack}/{range}.pbf`);
    expect(hosted.styles?.standard).toBe(`${BASE}styles/standard.json`);
    expect(written.get('fonts/Noto Sans Regular/256-511.pbf')).toBe('noto 256');
    expect(written.get('fonts/Source Sans Pro Regular/0-255.pbf')).toBe('source 0');
    expect(written.has('fonts/Source Sans Pro Regular/256-511.pbf')).toBe(false);
    expect(written.get('sprites/liberty/default.png')).toBe('png');
    expect(written.has('sprites/liberty/default@2x.png')).toBe(false);

    const standard = JSON.parse(written.get('styles/standard.json') ?? '{}');

    expect(standard.glyphs).toBe(`${BASE}fonts/{fontstack}/{range}.pbf`);
    // Its sprite not on its server: kept as the style gives it, not pointed at files the folder has not
    expect(standard.sprite).toBe('https://data.geopf.fr/sprite/PlanIgn');
    expect(JSON.parse(written.get('styles/liberty.json') ?? '{}').sprite).toBe(`${BASE}sprites/liberty/default`);
    expect(standard.sources.tiles.tiles).toEqual(['https://tiles.example.org/{z}/{x}/{y}.pbf']);
  });

  test('the arguments', () => {
    expect(parseArguments(['out', '--base', 'https://maps.example.mil/isard', '--only', 'fonts,styles'])).toEqual({
      folder: 'out',
      base: 'https://maps.example.mil/isard/',
      parts: ['fonts', 'styles'],
      lastCode: 0xffff,
    });
    expect(parseArguments(['--last-code', '0x24f', '--base', '/isard/', 'out']).lastCode).toBe(0x24f);
    expect(parseArguments(['out', '--base=https://maps.example.mil/isard/']).base).toBe(
      'https://maps.example.mil/isard/',
    );
    expect(() => parseArguments(['out'])).toThrow('usage: isard-assets');
    expect(() => parseArguments(['out', '--base', '/i/', '--last-code', 'abc'])).toThrow('usage: isard-assets');
    expect(() => parseArguments(['out', '--base', '/i/', '--only', 'nothing'])).toThrow('usage: isard-assets');
    expect(() => parseArguments(['out', '--base', '/i/', '--fonts'])).toThrow('usage: isard-assets');
  });
});
