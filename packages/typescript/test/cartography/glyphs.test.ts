import { describe, expect, test } from 'bun:test';
import { Glyphs } from '../../src/cartography/glyphs.ts';
import type { Engine } from '../../src/generated/wasm/isard_webgpu.js';

/** An engine recording the ranges it is given: font, first code point, byte length (undefined: none) */
const recording = () => {
  const given: [string, number, number | undefined][] = [];
  const failed: [string, number][] = [];
  const engine = {
    addGlyphRange: (font: string, start: number, bytes: Uint8Array | undefined) => {
      given.push([font, start, bytes?.length]);
    },
    glyphRangeFailed: (font: string, start: number) => {
      failed.push([font, start]);

      return 5000;
    },
  } as unknown as Engine;

  return { given, failed, engine };
};

/** Runs `act` with `fetch` answering `respond` for each URL asked, the URLs recorded */
const withFetch = async (respond: (url: string) => Response, act: (urls: string[]) => Promise<void>) => {
  const original = globalThis.fetch;
  const urls: string[] = [];

  globalThis.fetch = (async (url: string) => {
    urls.push(url);

    return respond(url);
  }) as unknown as typeof fetch;
  try {
    await act(urls);
  } finally {
    globalThis.fetch = original;
  }
};

describe('glyph ranges', () => {
  test('each range fetched once while two layers ask for it, its bytes given to the engine', async () => {
    const { given, engine } = recording();

    await withFetch(
      () => new Response(new Uint8Array(5)),
      async (urls) => {
        const glyphs = new Glyphs(() => engine, '{fontstack}/{range}');

        await Promise.all([
          glyphs.load(['Noto Sans Bold', 'Noto Sans Bold'], Uint32Array.of(0, 256)),
          glyphs.load(['Noto Sans Bold'], Uint32Array.of(0)),
        ]);
        expect(urls).toEqual(['Noto%20Sans%20Bold/0-255', 'Noto%20Sans%20Bold/256-511']);
        expect(given).toEqual([
          ['Noto Sans Bold', 0, 5],
          ['Noto Sans Bold', 256, 5],
        ]);
      },
    );
  });

  test('a range not there given as none, one that failed for a passing reason said so, to be asked for again', async () => {
    const { given, failed, engine } = recording();
    const pauses: (number | undefined)[] = [];
    const answers = [
      () => new Response(null, { status: 404 }),
      () => new Response(null, { status: 503 }),
      () => {
        throw new TypeError('no answer');
      },
    ];
    const warn = console.warn;

    console.warn = () => {};
    try {
      for (const answer of answers) {
        await withFetch(answer, async () => {
          pauses.push(await new Glyphs(() => engine, '{fontstack}/{range}').load(['f'], Uint32Array.of(512)));
        });
      }
    } finally {
      console.warn = warn;
    }
    expect(given).toEqual([['f', 512, undefined]]);
    expect(failed).toEqual([
      ['f', 512],
      ['f', 512],
    ]);
    expect(pauses).toEqual([undefined, 5000, 5000]);
  });

  test('a range refused is asked for again (the page may renew its credentials), the refusal said once, without its key', async () => {
    const { failed, engine } = recording();
    const said: unknown[] = [];
    const warn = console.warn;

    console.warn = (...what: unknown[]) => said.push(what);
    try {
      await withFetch(
        () => new Response(null, { status: 403 }),
        async () => {
          const glyphs = new Glyphs(() => engine, 'https://glyphs.test/{fontstack}/{range}?key=s3cret');

          expect(await glyphs.load(['f'], Uint32Array.of(0))).toBe(5000);
          expect(await glyphs.load(['f'], Uint32Array.of(0))).toBe(5000);
        },
      );
    } finally {
      console.warn = warn;
    }
    expect(failed).toEqual([
      ['f', 0],
      ['f', 0],
    ]);
    expect(said).toHaveLength(1);
    expect(String(said)).toContain('glyphs.test');
    expect(String(said)).not.toContain('s3cret');
  });
});
