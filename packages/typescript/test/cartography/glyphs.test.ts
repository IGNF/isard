import { describe, expect, test } from 'bun:test';
import { Glyphs } from '../../src/cartography/glyphs.ts';
import type { Engine } from '../../src/wasm/isard_webgpu.js';

/** An engine recording the ranges it is given: font, first code point, byte length (undefined: none) */
const recording = () => {
  const given: [string, number, number | undefined][] = [];
  const engine = {
    addGlyphRange: (font: string, start: number, bytes: Uint8Array | undefined) => {
      given.push([font, start, bytes?.length]);
    },
  } as unknown as Engine;

  return { given, engine };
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

  test('a range that could not be fetched given as none, for the engine not to ask for it again', async () => {
    const { given, engine } = recording();
    const warn = console.warn;

    console.warn = () => {};
    try {
      await withFetch(
        () => new Response(null, { status: 404 }),
        async () => {
          await new Glyphs(() => engine, '{fontstack}/{range}').load(['f'], Uint32Array.of(512));
        },
      );
    } finally {
      console.warn = warn;
    }
    expect(given).toEqual([['f', 512, undefined]]);
  });
});
