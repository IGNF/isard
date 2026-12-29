/**
 * The calls a page's engine makes to the GPU and the bytes it sends there, counted at the API whichever the engine
 * draws with: WebGPU (isard) or WebGL 2 (MapLibre). Installed before the engine is made, on the page's main thread:
 * what an engine would draw from a worker is not counted, and then said not measured rather than 0.
 */

/** The counts per frame of a phase; undefined: a call the engine's API does not have */
export interface GpuCounts {
  draws: number;
  textureUploads: number;
  bufferUploads: number;
  /** The bytes of the uploads, MB */
  uploadMb: number;
  /** WebGL only: WebGPU binds its textures in groups and keeps no state to read back */
  bindTexture?: number;
  getParameter?: number;
}

/** What is counted since the page started */
export interface GpuTotals {
  /** Every call wrapped here, of each API: none, and the engine was not measured */
  webGpuCalls: number;
  webGlCalls: number;
  draws: number;
  textureUploads: number;
  bufferUploads: number;
  bytes: number;
  bindTexture: number;
  getParameter: number;
}

const totals: GpuTotals = {
  webGpuCalls: 0,
  webGlCalls: 0,
  draws: 0,
  textureUploads: 0,
  bufferUploads: 0,
  bytes: 0,
  bindTexture: 0,
  getParameter: 0,
};

/** The totals now, to give `gpuPerFrame` at the end of a phase */
export const gpuTotals = (): GpuTotals => ({ ...totals });

type Counted = 'draws' | 'textureUploads' | 'bufferUploads' | 'bindTexture' | 'getParameter';

/** The bytes a WebGL upload sends: its data's (its last argument, or a buffer's second), or an image's RGBA (an
 * `ImageBitmap`, a canvas) */
const webGlBytes = (args: unknown[]): number => {
  const data = [args.at(-1), args[1]].find((a) => ArrayBuffer.isView(a) || a instanceof ArrayBuffer);

  if (data) return data.byteLength;

  const image = args.at(-1);

  return image instanceof ImageBitmap || image instanceof HTMLCanvasElement || image instanceof OffscreenCanvas
    ? image.width * image.height * 4
    : 0;
};

/** The bytes `writeBuffer(buffer, bufferOffset, data, dataOffset, size)` sends: its offset and size count the elements
 * of a typed array, the bytes of any other data (WebGPU, § 19.2) */
const writeBufferBytes = ([, , data, dataOffset, size]: unknown[]): number => {
  const { byteLength, BYTES_PER_ELEMENT = 1 } = data as ArrayBuffer & { BYTES_PER_ELEMENT?: number };

  return typeof size === 'number'
    ? size * BYTES_PER_ELEMENT
    : byteLength - (typeof dataOffset === 'number' ? dataOffset : 0) * BYTES_PER_ELEMENT;
};

/** The texels of a `GPUExtent3D`, given as a list or by name */
const extentTexels = (size: unknown): number => {
  const [width = 1, height = 1, layers = 1] = Array.isArray(size)
    ? (size as number[])
    : [(size as GPUExtent3DDict).width, (size as GPUExtent3DDict).height, (size as GPUExtent3DDict).depthOrArrayLayers];

  return width * height * layers;
};

const WEB_GL: Record<string, [counted: Counted, bytes?: (args: unknown[]) => number]> = {
  drawElements: ['draws'],
  drawArrays: ['draws'],
  drawElementsInstanced: ['draws'],
  drawArraysInstanced: ['draws'],
  texImage2D: ['textureUploads', webGlBytes],
  texSubImage2D: ['textureUploads', webGlBytes],
  texImage3D: ['textureUploads', webGlBytes],
  texSubImage3D: ['textureUploads', webGlBytes],
  bufferData: ['bufferUploads', webGlBytes],
  bufferSubData: ['bufferUploads', webGlBytes],
  bindTexture: ['bindTexture'],
  getParameter: ['getParameter'],
};

const RENDER_PASS: typeof WEB_GL = {
  draw: ['draws'],
  drawIndexed: ['draws'],
  drawIndirect: ['draws'],
  drawIndexedIndirect: ['draws'],
};

const QUEUE: typeof WEB_GL = {
  writeBuffer: ['bufferUploads', writeBufferBytes],
  writeTexture: ['textureUploads', ([, data]) => (data as ArrayBufferView).byteLength],
  copyExternalImageToTexture: ['textureUploads', ([, , size]) => extentTexels(size) * 4],
};

/** Counts the calls of `prototype` named in `calls`, each still made */
const wrap = (prototype: object, api: 'webGpuCalls' | 'webGlCalls', calls: typeof WEB_GL): void => {
  const methods = prototype as Record<string, unknown>;

  Object.entries(calls).forEach(([name, [counted, bytes]]) => {
    const call = methods[name];

    if (typeof call !== 'function') return;
    methods[name] = function (this: unknown, ...args: unknown[]) {
      totals[api]++;
      totals[counted]++;
      totals.bytes += bytes?.(args) ?? 0;

      return call.apply(this, args);
    };
  });
};

/** Counts from now on: call before the engine is made */
export const countGpuCalls = (): void => {
  wrap(WebGL2RenderingContext.prototype, 'webGlCalls', WEB_GL);
  if (typeof GPUDevice === 'undefined') return;

  wrap(GPURenderPassEncoder.prototype, 'webGpuCalls', RENDER_PASS);
  wrap(GPUQueue.prototype, 'webGpuCalls', QUEUE);

  // A buffer made with its content: mapped as it is made, written by the page, sent whole at its unmapping
  const createBuffer = GPUDevice.prototype.createBuffer;

  GPUDevice.prototype.createBuffer = function (this: GPUDevice, descriptor: GPUBufferDescriptor) {
    if (descriptor.mappedAtCreation) {
      totals.webGpuCalls++;
      totals.bufferUploads++;
      totals.bytes += descriptor.size;
    }

    return createBuffer.call(this, descriptor);
  };
};

/** The counts a frame between two totals, `frames` apart; undefined when no call was ever seen (an engine drawing from a
 * worker, or with another API): not measured, which is not 0 */
export const gpuPerFrame = (before: GpuTotals, after: GpuTotals, frames: number): GpuCounts | undefined => {
  if (after.webGpuCalls + after.webGlCalls === 0) return undefined;

  const perFrame = (name: Counted | 'bytes') => (after[name] - before[name]) / Math.max(frames, 1);
  const tenths = (v: number) => Math.round(v * 10) / 10;

  return {
    draws: tenths(perFrame('draws')),
    textureUploads: tenths(perFrame('textureUploads')),
    bufferUploads: tenths(perFrame('bufferUploads')),
    uploadMb: Math.round((perFrame('bytes') / 1048576) * 100) / 100,
    ...(after.webGlCalls > 0 && {
      bindTexture: tenths(perFrame('bindTexture')),
      getParameter: tenths(perFrame('getParameter')),
    }),
  };
};
