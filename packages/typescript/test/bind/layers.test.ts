/** What the framework bindings do when a layer's description changes, and the order of their layers */
import { describe, expect, test } from 'bun:test';
import { applyLayerChange, type BoundLayerSpec, LayerOrder, layerChange } from '../../src/bind/layers.ts';
import { arrange, arrangeOne } from '../../src/layers/arrange.ts';
import type { Layer } from '../../src/layers/layers.ts';
import type { GeoMap, LayerSpec } from '../../src/map.ts';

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

    applyLayerChange(layer, { type: 'lines', data: [] }, next, {
      rebuild: false,
      style: { color: '#f00' },
      own: { data },
    });

    const ground: LayerSpec = { type: 'ground', code: '', anchor: [0, 0], uniforms: { t: 1 } };

    applyLayerChange(layer, { ...ground, uniforms: {} }, ground, {
      rebuild: false,
      style: {},
      own: { uniforms: { t: 1 } },
    });
    expect(calls).toEqual([
      ['data', data],
      ['style', { color: '#f00' }],
      ['uniform', 't', 1],
    ]);
  });

  test('what is refused stops nothing of the rest, and is left out of the description followed', () => {
    const calls: unknown[] = [];
    const layer = {
      setData: (d: unknown) => calls.push(d),
      setStyle: (style: object) => {
        if ('color' in style) throw new Error('no color');
        calls.push(style);
      },
    } as unknown as Layer;
    const prev: LayerSpec = { type: 'lines', data: [], width: 1 };
    const next: LayerSpec = { type: 'lines', data, color: 'nocolor', width: 2 };
    const change = layerChange(prev, next);

    if (!change || change.rebuild) throw new Error('rebuilt');

    const { refusals, followed } = applyLayerChange(layer, prev, next, change);

    expect([...refusals.keys()]).toEqual(['color']);
    expect(calls).toEqual([data, { width: 2 }]);
    expect(followed).toEqual({ type: 'lines', data, width: 2 });
  });

  test('values are given after new data, which drops those of the former, though they did not change', () => {
    const calls: string[] = [];
    const layer = { setData: () => calls.push('data'), setValues: () => calls.push('values') } as unknown as Layer;
    const values = Float32Array.of(1, 2);
    const prev: BoundLayerSpec = { type: 'circles', values, data: [] };

    for (const next of [
      { ...prev, data },
      { ...prev, values: Float32Array.of(3), data },
    ]) {
      const change = layerChange(prev, next);

      if (!change || change.rebuild) throw new Error('rebuilt');
      applyLayerChange(layer, prev, next, change);
    }
    expect(calls).toEqual(['data', 'values', 'data', 'values']);
  });

  test('a dictionary refused in part: the entries taken are followed, so that the former ones set them back', () => {
    const uniforms: Record<string, unknown> = {};
    const layer = {
      setUniform: (name: string, value: unknown) => {
        if (name === 'c') throw new Error('no uniform c');
        uniforms[name] = value;
      },
    } as unknown as Layer;
    const prev: LayerSpec = { type: 'ground', code: '', anchor: [0, 0], uniforms: { a: 1 } };
    const next: LayerSpec = { ...prev, uniforms: { a: 2, c: 3 } };
    const change = layerChange(prev, next);

    if (!change || change.rebuild) throw new Error('rebuilt');

    const { refusals, followed } = applyLayerChange(layer, prev, next, change);

    expect([...refusals.keys()]).toEqual(['uniforms']);
    expect(followed).toEqual({ ...prev, uniforms: { a: 2 } });

    const back = layerChange(followed, prev);

    if (!back || back.rebuild) throw new Error('rebuilt');
    applyLayerChange(layer, followed, prev, back);
    expect(uniforms).toEqual({ a: 1 });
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
    if (change && !change.rebuild) applyLayerChange(layer, prev, next, change);
    expect(calls).toEqual([
      ['anchor', [1, 2], 5],
      ['attribute', 'position', position],
      ['indices', [0]],
      ['counts', { vertices: undefined, instances: 4 }],
    ]);
  });
});

describe('LayerOrder', () => {
  type Around = Parameters<GeoMap['arrangeLayer']>;

  /** A map's layers, bottom first, moved as the map does (under another, or on top of all), a new one put under the
   * basemap's labels, or over them (`on top`: texts) */
  const stackOf = (...names: string[]) => {
    const stack: Layer[] = [];
    const nameOf = new Map<Layer, string>();
    let moves = 0;
    const made = (name: string) => {
      const layer = {
        moveBefore: (other: Layer | undefined) => {
          moves++;
          stack.splice(stack.indexOf(layer), 1);
          stack.splice(other ? stack.indexOf(other) : stack.length, 0, layer);
        },
      } as unknown as Layer;

      nameOf.set(layer, name);

      return layer;
    };
    const labels = made('labels');

    stack.push(...names.map(made), labels);

    return {
      map: { arrangeLayer: (...[layer, around]: Around) => arrangeOne(stack, layer, around) },
      arrange: (wanted: readonly Layer[]) => arrange(stack, wanted),
      add: (name: string, place: 'under labels' | 'on top' = 'under labels') => {
        const layer = made(name);

        stack.splice(place === 'on top' ? stack.length : stack.indexOf(labels), 0, layer);

        return layer;
      },
      replace: (old: Layer, name: string) => {
        const layer = made(name);

        stack.splice(stack.indexOf(old), 1, layer);

        return layer;
      },
      names: () => stack.map((layer) => nameOf.get(layer)),
      moves: () => moves,
    };
  };

  test('a layer goes under those of a greater order, over those of its own', () => {
    const { map, add, replace, names, moves } = stackOf();
    const order = new LayerOrder(map);
    const a = add('a');

    order.place(a, 1);
    const b = add('b');

    order.place(b, 0);
    expect(names()).toEqual(['b', 'a', 'labels']);
    order.place(add('c'), 1);
    expect(names()).toEqual(['b', 'a', 'c', 'labels']);
    const before = moves();

    // Made anew in its place: nothing to move
    order.place(replace(b, 'b2'), 0, { old: b });
    expect(names()).toEqual(['b2', 'a', 'c', 'labels']);
    expect(moves()).toBe(before);
  });

  test('by rank: a layer declared first but come last goes under those declared after it', () => {
    const { map, add, names } = stackOf();
    const order = new LayerOrder(map);
    // Ranks taken as the components first render, in their declared order: the ground first, the buildings after
    const [groundRank, buildingsRank] = [order.rank(), order.rank()];

    // The buildings come first; the ground once its tiles are there, under them all the same
    order.place(add('buildings'), 0, { rank: buildingsRank });
    order.place(add('ground'), 0, { rank: groundRank });
    expect(names()).toEqual(['ground', 'buildings', 'labels']);
  });

  test("a layer raised over the others goes right over them, under the basemap's labels", () => {
    const { map, add, names } = stackOf();
    const order = new LayerOrder(map);
    const [a] = ['a', 'b', 'c'].map((name) => {
      const layer = add(name);

      order.place(layer, 0);

      return layer;
    }) as [Layer];

    order.place(a, 5, { old: a });
    expect(names()).toEqual(['b', 'c', 'a', 'labels']);
    // Down again: back under those it was declared before
    order.place(a, 0, { old: a });
    expect(names()).toEqual(['a', 'b', 'c', 'labels']);
  });

  test("under texts, which stand over the basemap's labels, the other layers stay under these labels", () => {
    const { map, add, replace, names, moves } = stackOf();
    const order = new LayerOrder(map);
    const [fills, , texts] = [add('fills'), add('lines'), add('texts', 'on top')];

    order.place(fills, 0);
    order.place(texts, 1);
    expect(names()).toEqual(['fills', 'lines', 'labels', 'texts']);
    expect(moves()).toBe(0);
    const [late] = [add('late')];

    order.place(late, 0);
    expect(names()).toEqual(['fills', 'lines', 'late', 'labels', 'texts']);
    order.place(replace(fills, 'fills2'), 0, { old: fills });
    expect(moves()).toBe(0);
  });

  test('a layer the page moved by hand stays there when another is mounted', () => {
    const { map, add, names } = stackOf();
    const order = new LayerOrder(map);
    const a = add('a');

    order.place(a, 0);
    order.place(add('b'), 0);
    a.moveBefore(undefined as never);
    order.place(add('c'), 0);
    expect(names()).toEqual(['b', 'c', 'labels', 'a']);
  });

  test('a layer made anew and raised at once goes to its new place', () => {
    const { map, add, replace, names } = stackOf();
    const order = new LayerOrder(map);
    const a = add('a');

    order.place(a, 0);
    order.place(add('b'), 0);
    order.place(replace(a, 'a2'), 1, { old: a });
    expect(names()).toEqual(['b', 'a2', 'labels']);
  });

  test.each([
    ['reversed', ['c', 'b', 'a'], ['c', 'b', 'a', 'labels', 't', 'u']],
    ['a new first layer', ['c', 'a', 'b'], ['c', 'a', 'b', 'labels', 't', 'u']],
    ['given twice', ['a', 'a', 'b'], ['a', 'b', 'c', 'labels', 't', 'u']],
    ['in order, texts last', ['a', 'c', 't'], ['a', 'b', 'c', 'labels', 't', 'u']],
    ['a fill over one text', ['t', 'a'], ['b', 'c', 'labels', 't', 'a', 'u']],
    ['a fill over two texts', ['t', 'u', 'a'], ['b', 'c', 'labels', 't', 'u', 'a']],
  ])('an order declared at once: %s', (_, wanted, expected) => {
    const { add, arrange, names } = stackOf();
    const layers = new Map(['a', 'b', 'c'].map((name) => [name, add(name)]));

    for (const name of ['t', 'u']) layers.set(name, add(name, 'on top'));
    arrange(wanted.flatMap((name) => layers.get(name) ?? []));
    expect(names()).toEqual(expected);
  });
});
