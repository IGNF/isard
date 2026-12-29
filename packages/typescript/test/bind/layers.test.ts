/** What the framework bindings do when a layer's description changes, and the order of their layers */
import { describe, expect, test } from 'bun:test';
import { applyLayerChange, LayerOrder, layerChange } from '../../src/bind/layers.ts';
import type { Layer } from '../../src/layers/layers.ts';
import type { LayerSpec } from '../../src/map.ts';

const data = { type: 'FeatureCollection' as const, features: [] };

describe('layerChange', () => {
  test('nothing changed: values compared by identity', () => {
    const spec: LayerSpec = { type: 'lines', data, color: '#000', width: 2 };

    expect(layerChange(spec, { ...spec })).toBeUndefined();
  });

  test('the data and the style of a feature layer: updated', () => {
    const next = { type: 'lines', data: { ...data }, color: '#f00' } as const;

    expect(layerChange({ type: 'lines', data, color: '#000' }, next)).toEqual({
      rebuild: false,
      style: { color: '#f00' },
      own: { data: next.data },
    });
  });

  test('what is set at creation, a key taken away, another type: made anew', () => {
    const raster: LayerSpec = { type: 'raster', url: 'a/{z}/{x}/{y}.png', opacity: 1 };

    expect(layerChange(raster, { ...raster, opacity: 0.5 })).toEqual({
      rebuild: false,
      style: { opacity: 0.5 },
      own: {},
    });
    expect(layerChange(raster, { ...raster, url: 'b/{z}/{x}/{y}.png' })).toEqual({ rebuild: true });
    expect(layerChange(raster, { type: 'raster', url: raster.url })).toEqual({ rebuild: true });
    expect(layerChange(raster, { type: 'tiles3d', url: 't.json' })).toEqual({ rebuild: true });

    const tiles: LayerSpec = { type: 'tiles3d', url: 't.json' };

    expect(layerChange(tiles, { ...tiles, color: '#ccc' })).toEqual({
      rebuild: false,
      style: { color: '#ccc' },
      own: {},
    });
    expect(layerChange(tiles, { ...tiles, geoid: true })).toEqual({ rebuild: true });

    // A drape by its own setter (`setDrape`), the layer kept
    const drape = { raster: {} as never };

    expect(layerChange(tiles, { ...tiles, drape })).toEqual({ rebuild: false, style: {}, own: { drape } });

    // On extrusions too, not taken for their style
    const blocks: LayerSpec = { type: 'extrusions', data: [] };

    expect(layerChange(blocks, { ...blocks, drape })).toEqual({ rebuild: false, style: {}, own: { drape } });

    // And on models
    const models: LayerSpec = { type: 'models', url: 'm.glb', instances: [] };

    expect(layerChange(models, { ...models, drape })).toEqual({ rebuild: false, style: {}, own: { drape } });

    // A raster's mask by its own setter (`setMask`)
    const mask = { polygons: data };

    expect(layerChange(raster, { ...raster, mask })).toEqual({ rebuild: false, style: {}, own: { mask } });
  });

  test('the instances of models and the uniforms of a ground shader: their own setters', () => {
    const instances = [{ lonLat: [2, 48] as [number, number] }];
    const models: LayerSpec = { type: 'models', url: 'm.glb', instances: [] };

    expect(layerChange(models, { ...models, instances })).toEqual({ rebuild: false, style: {}, own: { instances } });

    const ground: LayerSpec = { type: 'ground', code: '', anchor: [0, 0], uniforms: { t: 0 } };
    const uniforms = { t: 1 };

    expect(layerChange(ground, { ...ground, uniforms })).toEqual({ rebuild: false, style: {}, own: { uniforms } });
  });

  test('trees made anew whatever changed: their kinds and heights are cut at creation', () => {
    const trees: LayerSpec = { type: 'trees', data: { type: 'FeatureCollection', features: [] } };

    expect(layerChange(trees, { ...trees, data: { type: 'FeatureCollection', features: [] } })).toEqual({
      rebuild: true,
    });
  });
});

describe('applyLayerChange', () => {
  test('calls the setters of what changed', () => {
    const calls: unknown[][] = [];
    const layer = {
      setData: (d: unknown) => calls.push(['data', d]),
      setStyle: (s: unknown) => calls.push(['style', s]),
      setUniform: (n: string, v: unknown) => calls.push(['uniform', n, v]),
    } as unknown as Layer;
    const next: LayerSpec = { type: 'lines', data, color: '#f00' };

    applyLayerChange(layer, next, { rebuild: false, style: { color: '#f00' }, own: { data } });

    const ground: LayerSpec = { type: 'ground', code: '', anchor: [0, 0], uniforms: { t: 1 } };

    applyLayerChange(layer, ground, { rebuild: false, style: {}, own: { uniforms: { t: 1 } } });
    expect(calls).toEqual([
      ['data', data],
      ['style', { color: '#f00' }],
      ['uniform', 't', 1],
    ]);
  });

  test("a shader layer's attributes, indices, counts and anchor: its own setters, the layer kept", () => {
    const calls: unknown[][] = [];
    const layer = {
      setAttribute: (n: string, a: unknown) => calls.push(['attribute', n, a]),
      setIndices: (i: unknown) => calls.push(['indices', i]),
      setCounts: (c: unknown) => calls.push(['counts', c]),
      setAnchor: (a: unknown, h: unknown) => calls.push(['anchor', a, h]),
    } as unknown as Layer;
    const position = { data: [0, 0, 0], size: 3 } as const;
    const prev: LayerSpec = { type: 'shader', code: '', anchor: [0, 0] };
    const next: LayerSpec = {
      ...prev,
      attributes: { position },
      indices: [0],
      instances: 4,
      anchor: [1, 2],
      altitude: 5,
    };
    const change = layerChange(prev, next);

    expect(change).toEqual({
      rebuild: false,
      style: {},
      own: { attributes: { position }, indices: [0], instances: 4, anchor: [1, 2], altitude: 5 },
    });
    if (change && !change.rebuild) applyLayerChange(layer, next, change);
    expect(calls).toEqual([
      ['anchor', [1, 2], 5],
      ['attribute', 'position', position],
      ['indices', [0]],
      ['counts', { vertices: undefined, instances: 4 }],
    ]);
  });
});

describe('LayerOrder', () => {
  /** Layers that record the layer they are moved under */
  const fake = (name: string, moves: string[]) =>
    ({ name, moveBefore: (other: { name: string }) => moves.push(`${name}<${other.name}`) }) as unknown as Layer;

  test('by order, then by arrival; a layer made anew keeps its place', () => {
    const moves: string[] = [];
    const order = new LayerOrder();
    const a = fake('a', moves);
    const b = fake('b', moves);
    const c = fake('c', moves);

    order.place(a, 1);
    order.place(b, 0); // under a
    order.place(c, 1); // above a: on top, not moved
    expect(moves).toEqual(['b<a']);

    const b2 = fake('b2', moves);

    order.place(b2, 0, { old: b });
    expect(moves).toEqual(['b<a', 'b2<a']);
    order.remove(a);
    order.place(a, 0); // above b2, under c
    expect(moves.at(-1)).toBe('a<c');
  });

  test('by rank: a layer declared first but come last goes under those declared after it', () => {
    const order = new LayerOrder();
    const moves: string[] = [];
    // Ranks taken as the components first render, in their declared order: the ground first, the buildings after
    const [groundRank, buildingsRank] = [order.rank(), order.rank()];
    const ground = fake('ground', moves);
    const buildings = fake('buildings', moves);

    // The buildings come first; the ground once its tiles are there, under them all the same
    order.place(buildings, 0, { rank: buildingsRank });
    order.place(ground, 0, { rank: groundRank });
    expect(moves).toEqual(['ground<buildings']);
  });

  /** A map's layers, bottom first, moved as the map does: under another, or on top of all */
  const stackOf = (...names: string[]) => {
    const stack: string[] = [...names];
    const layers = names.map(
      (name) =>
        ({
          name,
          moveBefore: (other: { name: string } | undefined) => {
            stack.splice(stack.indexOf(name), 1);
            stack.splice(other ? stack.indexOf(other.name) : stack.length, 0, name);
          },
        }) as unknown as Layer,
    );

    return { stack, layers };
  };

  test("a layer raised over the others goes right over them, under the basemap's labels", () => {
    const { stack, layers } = stackOf('a', 'b', 'c', 'labels');
    const order = new LayerOrder();

    layers.slice(0, 3).forEach((layer) => {
      order.place(layer, 0);
    });

    const [a] = layers as [Layer];

    order.place(a, 5, { old: a });
    expect(stack).toEqual(['b', 'c', 'a', 'labels']);
    // Down again: back under those it was declared before
    order.place(a, 0, { old: a });
    expect(stack).toEqual(['a', 'b', 'c', 'labels']);
  });

  test('a layer made anew and raised at once goes over the others', () => {
    // `a2` made in the place of `a`, as `map.rebuildLayer` leaves it
    const { stack, layers } = stackOf('a2', 'b', 'labels');
    const [a2, b] = layers as [Layer, Layer];
    // `a` declared under `b`, gone from the map since
    const a = { moveBefore: () => undefined } as unknown as Layer;
    const order = new LayerOrder();

    order.place(b, 1);
    order.place(a, 0);
    order.place(a2, 2, { old: a });
    expect(stack).toEqual(['b', 'a2', 'labels']);
  });
});
