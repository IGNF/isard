/** What a value of `matrix` (16 numbers, column-major) becomes when its clip depth, from 0 to 1 as WebGPU's, is turned
 * to WebGL's, from -1 to 1 (z' = 2z - w): given to the `map` or `Array.from` making the new matrix */
export const webglDepth =
  (matrix: ArrayLike<number>) =>
  (value: number, i: number): number =>
    i % 4 === 2 ? 2 * value - (matrix[i + 1] ?? 0) : value;
