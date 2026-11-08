import { afterEach, describe, expect, test } from 'bun:test';
import type { FeatureCollection } from '../../src/layers/features.ts';
import { followWfs } from '../../src/map/follow-wfs.ts';

const original = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = original;
});

/** A map whose view shows `tiles`, its move ending on `move` */
const host = (tiles: [number, number, number][]) => {
  const state = { tiles, listener: () => undefined as void };

  return {
    state,
    host: {
      tilesInView: () => state.tiles,
      onViewChange: (listener: () => void) => {
        state.listener = listener;

        return () => {
          state.listener = () => undefined;
        };
      },
    },
    move(next: [number, number, number][]) {
      state.tiles = next;
      state.listener();
    },
  };
};

/** The WFS answering each box with a feature of the tile (and one shared by all, id 'shared'); requests held until
 * `release`, their signals kept */
const wfs = () => {
  const asked: { box: string; signal: AbortSignal | undefined }[] = [];
  const waiting: (() => void)[] = [];

  globalThis.fetch = (async (input: URL, init?: RequestInit) => {
    const box = input.searchParams.get('BBOX') ?? '';

    asked.push({ box, signal: init?.signal ?? undefined });
    await new Promise<void>((resolve, reject) => {
      waiting.push(resolve);
      init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
    });

    return Response.json({
      type: 'FeatureCollection',
      features: [
        { type: 'Feature', id: box, geometry: null, properties: {} },
        { type: 'Feature', id: 'shared', geometry: null, properties: {} },
      ],
    });
  }) as typeof fetch;

  return {
    asked,
    release: async () => {
      waiting.splice(0).forEach((resolve) => {
        resolve();
      });
      await new Promise((resolve) => setTimeout(resolve, 200));
    },
  };
};

describe('followWfs', () => {
  test('the tiles in view asked box by box, their features to the layer once each, the tiles left cancelled', async () => {
    const service = wfs();
    const map = host([
      [16, 33175, 22545],
      [16, 33176, 22545],
    ]);
    const data: FeatureCollection[] = [];
    const followed = followWfs(
      map.host,
      { setData: (d) => data.push(d as FeatureCollection) },
      {
        typeName: 'BDTOPO_V3:batiment',
        zoom: 16,
      },
    );

    expect(service.asked).toHaveLength(2);
    // WFS 2.0 in EPSG:4326: latitude first, the box of the tile
    expect(service.asked[0]?.box).toMatch(/^48\.857\d*,2\.235\d*,48\.861\d*,2\.241\d*,urn:ogc:def:crs:EPSG::4326$/);
    expect(followed.pending).toBe(2);
    await service.release();
    // The shared feature once
    expect(data.at(-1)?.features.map((f) => f.id)).toHaveLength(3);
    expect(followed.pending).toBe(0);

    // Moved on: the new tile asked, the one left behind out of the layer's data; a request left behind cancelled
    map.move([[16, 33177, 22545]]);
    expect(service.asked).toHaveLength(3);
    map.move([[16, 33178, 22545]]);
    expect(service.asked[2]?.signal?.aborted).toBe(true);
    await service.release();
    expect(data.at(-1)?.features.map((f) => f.id)).toEqual([service.asked[3]?.box, 'shared']);

    // Back to a tile still kept: not asked again
    map.move([[16, 33175, 22545]]);
    expect(service.asked).toHaveLength(4);
    followed.stop();
    map.move([[16, 33179, 22545]]);
    expect(service.asked).toHaveLength(4);
  });
});
