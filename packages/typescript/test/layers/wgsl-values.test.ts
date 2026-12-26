/** The uniforms of a ground or a shader layer: their WGSL type read from how many numbers they hold, or given with their value */
import { describe, expect, test } from 'bun:test';
import { numbersOf, regionValues, textureValues, typeOf, uniformTypes } from '../../src/layers/wgsl-values.ts';

describe("a uniform's type and numbers", () => {
  test('a number is an f32, 2 to 4 numbers a vector, 9 and 16 a matrix', () => {
    expect(typeOf(0.5, 'ground')).toBe('f32');
    expect(numbersOf(0.5)).toEqual(Float64Array.of(0.5));
    expect(typeOf([1, 2, 3], 'ground')).toBe('vec3f');
    expect(numbersOf([1, 2, 3])).toEqual(Float64Array.of(1, 2, 3));
    expect(typeOf(new Array(16).fill(0), 'shader')).toBe('mat4x4f');
  });

  test('a type given is kept, with its value as numbers', () => {
    expect(typeOf({ type: 'u32', value: 3 }, 'ground')).toBe('u32');
    expect(numbersOf({ type: 'vec2i', value: [1, -1] })).toEqual(Float64Array.of(1, -1));
  });

  test('numbers whose type cannot be told are refused, the error naming the layer they were given to', () => {
    expect(() => typeOf([1, 2, 3, 4, 5], 'ground')).toThrow("a ground layer's uniform of 5 numbers needs its type");
    expect(() => uniformTypes({ wind: [1, 2, 3, 4, 5] }, 'shader')).toThrow(
      "a shader layer's uniform of 5 numbers needs its type",
    );
  });
});

describe('a texture and its regions', () => {
  test('a texture as the engine declares it: no depth is 0, its bytes those of its typed array', () => {
    const data = new Float32Array(2);

    expect(textureValues({ format: 'r32f', width: 2, height: 1, data })).toEqual(['r32f', 2, 1, 0, new Uint8Array(8)]);
    expect(textureValues({ format: 'rgba8', width: 4, height: 4, depth: 3 })).toEqual(['rgba8', 4, 4, 3, undefined]);
  });

  test("a region starts at the texture's corner, in its first layer, unless told", () => {
    expect(regionValues({ width: 8, height: 4 })).toEqual([0, 0, 0, 8, 4]);
    expect(regionValues({ x: 1, y: 2, layer: 3, width: 8, height: 4 })).toEqual([1, 2, 3, 8, 4]);
  });
});
