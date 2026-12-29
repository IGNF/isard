/** The GPU memory counted for the benchmark, on a stand-in of the browser's WebGL class */
import { afterAll, expect, test } from 'bun:test';

const CONSTANTS = {
  TEXTURE0: 0x84c0,
  TEXTURE_2D: 0x0de1,
  TEXTURE_3D: 0x806f,
  TEXTURE_2D_ARRAY: 0x8c1a,
  TEXTURE_CUBE_MAP: 0x8513,
  TEXTURE_CUBE_MAP_POSITIVE_X: 0x8515,
  TEXTURE_CUBE_MAP_NEGATIVE_Z: 0x851a,
  RGBA: 0x1908,
  RGBA8: 0x8058,
  UNSIGNED_BYTE: 0x1401,
};
const METHODS = [
  'activeTexture',
  'bindTexture',
  'bindBuffer',
  'bindVertexArray',
  'bindRenderbuffer',
  'bufferData',
  'texImage2D',
  'texImage3D',
  'texStorage2D',
  'texStorage3D',
  'compressedTexImage2D',
  'generateMipmap',
  'renderbufferStorage',
  'renderbufferStorageMultisample',
  'deleteBuffer',
  'deleteTexture',
  'deleteRenderbuffer',
];

class Context {}

Object.assign(Context.prototype, CONSTANTS, Object.fromEntries(METHODS.map((name) => [name, () => undefined])));
Reflect.set(globalThis, 'WebGL2RenderingContext', Context);
afterAll(() => {
  Reflect.deleteProperty(globalThis, 'WebGL2RenderingContext');
});

const { countGpuMemory, gpuBytes } = await import('./gpu-memory.ts');

countGpuMemory();

const { TEXTURE_2D, TEXTURE_2D_ARRAY, TEXTURE_CUBE_MAP, TEXTURE_CUBE_MAP_POSITIVE_X, RGBA, RGBA8, UNSIGNED_BYTE } =
  CONSTANTS;
const gl = new Context() as unknown as WebGL2RenderingContext;

/** The bytes `work` adds to those held */
const added = (work: () => void): number => {
  const before = gpuBytes();

  work();

  return gpuBytes() - before;
};

test('the mip levels WebGL makes are counted, once however often they are made, and let go with the texture', () => {
  const texture = {} as WebGLTexture;

  gl.bindTexture(TEXTURE_2D, texture);
  expect(added(() => gl.texImage2D(TEXTURE_2D, 0, RGBA8, 4, 2, 0, RGBA, UNSIGNED_BYTE, null))).toBe(4 * 2 * 4);
  // 2 × 1, then 1 × 1
  expect(added(() => gl.generateMipmap(TEXTURE_2D))).toBe((2 + 1) * 4);
  expect(added(() => gl.generateMipmap(TEXTURE_2D))).toBe(0);
  expect(added(() => gl.deleteTexture(texture))).toBe(-(8 + 2 + 1) * 4);
});

test("a cube map's six faces and an array's layers have their mip levels", () => {
  gl.bindTexture(TEXTURE_CUBE_MAP, {} as WebGLTexture);
  Array.from({ length: 6 }, (_, face) =>
    gl.texImage2D(TEXTURE_CUBE_MAP_POSITIVE_X + face, 0, RGBA8, 2, 2, 0, RGBA, UNSIGNED_BYTE, null),
  );
  expect(added(() => gl.generateMipmap(TEXTURE_CUBE_MAP))).toBe(6 * 4);

  gl.bindTexture(TEXTURE_2D_ARRAY, {} as WebGLTexture);
  gl.texImage3D(TEXTURE_2D_ARRAY, 0, RGBA8, 2, 2, 5, 0, RGBA, UNSIGNED_BYTE, null);
  expect(added(() => gl.generateMipmap(TEXTURE_2D_ARRAY))).toBe(5 * 4);
});

test('storage given with its levels is not counted again when they are filled', () => {
  gl.bindTexture(TEXTURE_2D, {} as WebGLTexture);
  expect(added(() => gl.texStorage2D(TEXTURE_2D, 2, RGBA8, 2, 2))).toBe((4 + 1) * 4);
  expect(added(() => gl.generateMipmap(TEXTURE_2D))).toBe(0);
});
