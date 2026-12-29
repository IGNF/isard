import { describe, expect, test } from 'bun:test';
import type { Layer } from 'isard';
import { arrange } from 'isard/layers/arrange';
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

        return { remove: () => undefined } as unknown as Layer;
      }) as never,
      arrangeLayers: () => undefined,
    },
    evaluate: () => undefined,
    onRefused: (id) => refused.push(id),
  });

  return { layers, added, refused };
};

/** A layer of `orderedMap` */
interface Placed {
  name: string;
  remove(): void;
  moveBefore(other: Placed | undefined): void;
  setData(data: unknown): void;
  setValues(values: unknown): void;
}

/** A map that keeps the order of its layers as isard's does, the last on top, each named by its `name` option; what
 * each layer's `setData` and `setValues` were given is kept too */
const orderedMap = () => {
  const stack: Placed[] = [];
  const sent: unknown[][] = [];
  const add = ({ name }: { name: string }) => {
    const layer: Placed = {
      name,
      remove: () => stack.splice(stack.indexOf(layer), 1),
      moveBefore: (other: Placed | undefined) => {
        stack.splice(stack.indexOf(layer), 1);
        stack.splice(other ? stack.indexOf(other) : stack.length, 0, layer);
      },
      setData: (data: unknown) => sent.push(['data', data]),
      setValues: (values: unknown) => sent.push(['values', values]),
    };

    stack.push(layer);

    return layer;
  };
  const arrangeLayers = (wanted: readonly Layer[]) => arrange(stack as never, wanted);
  const layers = new Layers({
    map: { add: add as never, arrangeLayers },
    evaluate: () => undefined,
    onRefused: () => undefined,
  });

  return { layers, sent, order: () => stack.map(({ name }) => name) };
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

  test("the layers in the app's order, bottom first, after one is built again or their list is reordered", () => {
    const { layers, order } = orderedMap();
    const [a, b, c] = ['a', 'b', 'c'].map((name): MapLayer => ({ id: name, type: 'lines', name })) as [
      MapLayer,
      MapLayer,
      MapLayer,
    ];

    layers.set([a, b, c]);
    expect(order()).toEqual(['a', 'b', 'c']);

    // The middle one built again: it comes on top of the map, then back to its place
    layers.set([a, { ...b, width: 4 }, c]);
    expect(order()).toEqual(['a', 'b', 'c']);

    layers.set([c, a, { ...b, width: 4 }]);
    expect(order()).toEqual(['c', 'a', 'b']);

    // The same id twice: its last place
    layers.set([c, a, { ...b, width: 4 }, c]);
    expect(order()).toEqual(['a', 'b', 'c']);
  });

  test('values taken away with new data: the layer goes back to its own color', () => {
    const { layers, sent } = orderedMap();
    const data = { type: 'FeatureCollection', features: [] };
    const layer: MapLayer = { id: 'a', type: 'circles', data, values: [1, 2] };

    layers.set([layer]);
    expect(sent).toEqual([['values', Float32Array.of(1, 2)]]);

    layers.set([{ id: 'a', type: 'circles', data }]);
    expect(sent.slice(1)).toEqual([
      ['data', data],
      ['values', undefined],
    ]);

    // None before, none now: the data alone
    layers.set([{ id: 'a', type: 'circles', data: { ...data, name: 'new' } }]);
    expect(sent).toHaveLength(4);
  });
});
