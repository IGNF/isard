/** A ground layer's uniforms: their WGSL type read from how many numbers they hold, or given with their value */
import { describe, expect, test } from 'bun:test';
import { uniformOf } from '../../src/relief/ground.ts';

describe('uniformOf', () => {
  test('a number is an f32, 2 to 4 numbers a vector, 9 and 16 a matrix', () => {
    expect(uniformOf(0.5)).toEqual({ type: 'f32', values: [0.5] });
    expect(uniformOf([1, 2, 3])).toEqual({ type: 'vec3f', values: [1, 2, 3] });
    expect(uniformOf(new Array(16).fill(0)).type).toBe('mat4x4f');
  });

  test('a type given is kept, with its value as numbers', () => {
    expect(uniformOf({ type: 'u32', value: 3 })).toEqual({ type: 'u32', values: [3] });
    expect(uniformOf({ type: 'vec2i', value: [1, -1] })).toEqual({ type: 'vec2i', values: [1, -1] });
  });

  test('numbers whose type cannot be told are refused', () => {
    expect(() => uniformOf([1, 2, 3, 4, 5])).toThrow('a ground uniform of 5 numbers needs its type');
  });
});
