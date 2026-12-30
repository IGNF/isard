/** A matrix (16 numbers, column-major) whose clip depth goes from 0 to 1, as WebGPU's, with WebGL's, from -1 to 1:
 * z' = 2z - w */
export const webglDepth = (matrix: ArrayLike<number>): number[] =>
  Array.from(matrix, (value, i) => (i % 4 === 2 ? 2 * value - (matrix[i + 1] ?? 0) : value));
