/** Shader layers: the page's geometry and WGSL handed to the engine, and changed */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const CODE = '@vertex fn vertex(v: Vertex) -> @builtin(position) vec4f { return isard_clip(v.p); }';

describe('shader layers', () => {
  test('its code, uniforms, anchor and look, then its attributes, indices and counts', async () => {
    const { map, engine } = await create();
    const layer = map.addShaderLayer({
      code: CODE,
      anchor: [2.35, 48.85],
      altitude: 35,
      attributes: { p: { data: [0, 0, 0, 1, 0, 0, 0, 1, 0], size: 3 }, c: { data: [1, 2], size: 1, instanced: true } },
      indices: [0, 1, 2],
      instances: 2,
      blend: 'opaque',
      pickable: true,
      uniforms: { radius: 40, hovered: { type: 'i32', value: -1 } },
    });

    expect(engine.last('addShaderLayer')).toEqual([
      CODE,
      ['radius', 'hovered'],
      ['f32', 'i32'],
      2.35,
      48.85,
      35,
      'triangles',
      'opaque',
      // Solid: opaque by default
      true,
      false,
      true,
    ]);
    expect(engine.args('setShaderAttribute').map((call) => call.slice(1))).toEqual([
      ['p', Float32Array.of(0, 0, 0, 1, 0, 0, 0, 1, 0), 3, false],
      ['c', Float32Array.of(1, 2), 1, true],
    ]);
    expect(engine.last('setShaderIndices')).toEqual([layer.id, Uint32Array.of(0, 1, 2)]);
    expect(engine.last('setShaderCounts')).toEqual([layer.id, undefined, 2]);
    expect(engine.last('setShaderUniform')).toEqual([layer.id, 'hovered', Float64Array.of(-1)]);
  });

  test('changed: an attribute, the indices, the counts, a uniform, the anchor; an undeclared uniform throws', async () => {
    const { map, engine } = await create();
    const layer = map.addShaderLayer({ code: CODE, anchor: [0, 0], blend: 'alpha', uniforms: { t: 0 } });

    // Translucent: not solid unless asked
    expect(engine.last('addShaderLayer')?.[8]).toBe(false);
    layer.setAttribute('p', { data: Float32Array.of(1, 2, 3), size: 3 });
    expect(engine.last('setShaderAttribute')).toEqual([layer.id, 'p', Float32Array.of(1, 2, 3), 3, false]);
    layer.setIndices(undefined);
    expect(engine.last('setShaderIndices')).toEqual([layer.id, undefined]);
    layer.setCounts({ vertices: 6 });
    expect(engine.last('setShaderCounts')).toEqual([layer.id, 6, undefined]);
    layer.setUniform('t', 2);
    expect(engine.last('setShaderUniform')).toEqual([layer.id, 't', Float64Array.of(2)]);
    layer.setAnchor([1, 2], 10);
    expect(engine.last('setShaderAnchor')).toEqual([layer.id, 1, 2, 10]);
    expect(() => layer.setUniform('missing', 1)).toThrow('no uniform missing');
  });

  test('by its type (map.add), a solid translucent layer asked for', async () => {
    const { map, engine } = await create();

    map.add({ type: 'shader', code: CODE, anchor: [0, 0], solid: true });
    expect(engine.last('addShaderLayer')?.slice(6)).toEqual(['triangles', 'alpha', true, false, false]);
  });
});
