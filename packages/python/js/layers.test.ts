import { describe, expect, test } from 'bun:test';
import type { Layer } from 'isard';
import { Layers } from './layers.ts';
import type { MapLayer } from './protocol.ts';

/** A map that refuses the layers of an unknown kind, what it was given and what was told kept */
const mapOf = (known: string[]) => {
  const added: string[] = [];
  const refused: string[] = [];
  const layers = new Layers({
    map: {
      add: ((spec: { type: string }) => {
        if (!known.includes(spec.type)) throw new Error(`unknown layer type ${spec.type}`);
        added.push(spec.type);

        return { remove: () => undefined, moveBefore: () => undefined } as unknown as Layer;
      }) as never,
    },
    evaluate: () => undefined,
    onRefused: (id) => refused.push(id),
  });

  return { layers, added, refused };
};

const circles: MapLayer = { id: 'a', type: 'circles' };
const wrong: MapLayer = { id: 'b', type: 'circle' };
const lines: MapLayer = { id: 'c', type: 'lines' };

describe('layers', () => {
  test('a layer the map refuses is told, those after it are added', () => {
    const { layers, added, refused } = mapOf(['circles', 'lines']);

    layers.set([circles, wrong, lines]);

    expect(added).toEqual(['circles', 'lines']);
    expect(refused).toEqual(['b']);
    expect(layers.all).toHaveLength(2);
  });

  test('a refused layer is tried again when its options change, not with every change of another', () => {
    const { layers, added, refused } = mapOf(['circles', 'lines']);

    layers.set([wrong]);
    layers.set([wrong, lines]);
    expect(refused).toEqual(['b']);

    layers.set([{ id: 'b', type: 'circles' }, lines]);
    expect(added).toEqual(['lines', 'circles']);
  });
});
