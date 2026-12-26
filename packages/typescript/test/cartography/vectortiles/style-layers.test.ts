/**
 * From a vector basemap's style to its layers: the style layers `vectors()` draws, the style of its labels and the
 * sprites loaded for them, against `tests/fixtures/style-layers.json`. The fixture was recorded when the page worked them
 * out in TypeScript; the engine does now (`isard_layers::vector_tiles::layer`: `drawn_layers`, `labels_of_style`), which
 * `crates/domain/layers/tests/style_layers.rs` holds to the same cases.
 *
 *   ISARD_RECORD_STYLE_LAYERS=1 bun test test/cartography/vectortiles/style-layers.test.ts    records it again
 */
import { afterAll, describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import type { Style, StyleLayer } from '../../../src/style/style.ts';
import { setGlobals } from '../../shared/fakes.ts';
import { mapHarness } from '../../shared/map-harness.ts';

const FIXTURE = new URL('../../../../../tests/fixtures/style-layers.json', import.meta.url);

interface LayersCase {
  name: string;
  style: Style;
  /** The ids of the style layers the application keeps, null for all */
  keep: string[] | null;
  extraLayers: StyleLayer[];
  flatBuildings: boolean;
  /** The style layers drawn, in order */
  drawn: StyleLayer[];
}

interface LabelsCase {
  name: string;
  style: Style;
  keep: string[] | null;
  roofs: boolean;
  /** The files the server has */
  files: Record<string, unknown>;
  highDensity: boolean;
  /** The files asked, sorted, each once */
  asked: string[];
  /** The labels' style, as the tasks read it */
  labels: Record<string, unknown>;
}

const fixture: { layers: LayersCase[]; labels: LabelsCase[] } = JSON.parse(readFileSync(FIXTURE, 'utf8'));

/** The image every sheet is decoded to: 2 × 1 pixels */
const PIXELS = new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255]);

const { create } = await mapHarness();
const { VectorTiles } = await import('../../../src/cartography/vectortiles.ts');

const restore = setGlobals({
  createImageBitmap: async () => ({ width: 2, height: 1, close: () => undefined }),
  OffscreenCanvas: class {
    getContext() {
      return {
        drawImage: () => undefined,
        getImageData: (_x: number, _y: number, width: number, height: number) => ({ width, height, data: PIXELS }),
      };
    }
  },
});
afterAll(restore);

/** Lets the style, then the sprites, load */
const loaded = () => new Promise((resolve) => setTimeout(resolve, 20));

const keeps = (ids: string[] | null) => (layer: StyleLayer) => ids === null || ids.includes(layer.id);

describe("a vector basemap's style layers", () => {
  const drawn = async ({ style, keep, extraLayers, flatBuildings }: LayersCase): Promise<StyleLayer[]> => {
    const { map, engine } = await create();

    new VectorTiles(map, { style, flatBuildings }).vectors({ layers: keeps(keep), extraLayers });
    await loaded();

    return JSON.parse(String(engine.calls.find(([name]) => name === 'setVectorTileLayer')?.[1][1]));
  };

  fixture.layers.forEach((expected) => {
    test(expected.name, async () => {
      if (process.env.ISARD_RECORD_STYLE_LAYERS) expected.drawn = await drawn(expected);
      else expect(await drawn(expected)).toEqual(expected.drawn);
    });
  });
});

describe("a vector basemap's labels", () => {
  const labelled = async ({ style, keep, roofs, files, highDensity }: LabelsCase) => {
    const { map, engine } = await create();
    const asked: string[] = [];
    const restoreFetch = setGlobals({
      devicePixelRatio: highDensity ? 2 : 1,
      fetch: async (url: string) => {
        // The workers' module is fetched too
        if (url.startsWith('https:')) asked.push(url);

        return url in files ? new Response(JSON.stringify(files[url])) : new Response('', { status: 404 });
      },
    });

    new VectorTiles(map, { style }).labels({ layers: keeps(keep), occluded: roofs });
    await loaded();
    restoreFetch();

    // With its style, or after it
    const [name, args] =
      engine.calls
        .filter(([name, args]) => name === 'setVectorTileLabelStyle' || (name === 'setVectorTileLayer' && args[6]))
        .at(-1) ?? [];

    return {
      asked: [...new Set(asked)].sort(),
      labels: JSON.parse(String(name === 'setVectorTileLayer' ? args?.[6] : args?.[1])),
    };
  };

  fixture.labels.forEach((expected) => {
    test(expected.name, async () => {
      const { asked, labels } = await labelled(expected);

      if (process.env.ISARD_RECORD_STYLE_LAYERS) Object.assign(expected, { asked, labels });
      else expect({ asked, labels }).toEqual({ asked: expected.asked, labels: expected.labels });
    });
  });
});

afterAll(() => {
  if (process.env.ISARD_RECORD_STYLE_LAYERS) writeFileSync(FIXTURE, `${JSON.stringify(fixture, null, 2)}\n`);
});
