/** A ground layer's uniforms: their WGSL type read from how many numbers they hold, or given with their value */
import { describe, expect, test } from 'bun:test';
import { numbersOf, typeOf } from '../../src/relief/ground.ts';

describe("a uniform's type and numbers", () => {
  test('a number is an f32, 2 to 4 numbers a vector, 9 and 16 a matrix', () => {
    expect(typeOf(0.5)).toBe('f32');
    expect(numbersOf(0.5)).toEqual(Float64Array.of(0.5));
    expect(typeOf([1, 2, 3])).toBe('vec3f');
    expect(numbersOf([1, 2, 3])).toEqual(Float64Array.of(1, 2, 3));
    expect(typeOf(new Array(16).fill(0))).toBe('mat4x4f');
  });

  test('a type given is kept, with its value as numbers', () => {
    expect(typeOf({ type: 'u32', value: 3 })).toBe('u32');
    expect(numbersOf({ type: 'vec2i', value: [1, -1] })).toEqual(Float64Array.of(1, -1));
  });

  test('numbers whose type cannot be told are refused', () => {
    expect(() => typeOf([1, 2, 3, 4, 5])).toThrow('a ground uniform of 5 numbers needs its type');
  });
});
