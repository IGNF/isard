/** The GPU calls counted for the benchmark, on stand-ins of the browser's classes: what a scenario sent, or not measured */
import { afterAll, expect, test } from 'bun:test';

/** A stand-in of a browser's class, its methods doing nothing */
const standIn = (methods: string[]) => {
  const made = class {};

  methods.forEach((name) => {
    Reflect.set(made.prototype, name, () => name);
  });

  return made;
};

const CLASSES = {
  WebGL2RenderingContext: standIn(['drawArrays']),
  GPURenderPassEncoder: standIn(['draw', 'drawIndexed']),
  GPUQueue: standIn(['writeBuffer', 'writeTexture', 'copyExternalImageToTexture']),
  GPUDevice: standIn(['createBuffer']),
};

Object.entries(CLASSES).forEach(([name, made]) => {
  Reflect.set(globalThis, name, made);
});
afterAll(() => {
  Object.keys(CLASSES).forEach((name) => {
    Reflect.deleteProperty(globalThis, name);
  });
});

const { countGpuCalls, gpuPerFrame, gpuTotals } = await import('./gpu-calls.ts');

const call = (name: keyof typeof CLASSES, method: string, ...args: unknown[]) =>
  Reflect.get(CLASSES[name].prototype, method).call(new CLASSES[name](), ...args);

test('an engine drawing with WebGPU is measured, and one never seen is not 0', () => {
  countGpuCalls();

  const start = gpuTotals();

  expect(gpuPerFrame(start, gpuTotals(), 60)).toBeUndefined();

  // Two frames: three draws each, and 1 MiB (1048576 bytes) a frame
  Array.from({ length: 6 }).forEach(() => {
    expect(call('GPURenderPassEncoder', 'draw', 3)).toBe('draw');
  });
  call('GPUQueue', 'writeBuffer', {}, 0, new Float32Array(131072 + 8), 8); // 131072 floats of 4 bytes: 0.5 MiB
  call('GPUQueue', 'writeTexture', {}, new Uint8Array(524288)); // 0.5 MiB
  call('GPUQueue', 'copyExternalImageToTexture', {}, {}, [256, 256]); // RGBA: 0.25 MiB
  call('GPUDevice', 'createBuffer', { size: 786432, mappedAtCreation: true }); // 0.75 MiB
  call('GPUDevice', 'createBuffer', { size: 999 });

  expect(gpuPerFrame(start, gpuTotals(), 2)).toEqual({ draws: 3, textureUploads: 1, bufferUploads: 1, uploadMb: 1 });
});
