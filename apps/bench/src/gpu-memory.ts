/**
 * The GPU memory a page's engine holds, counted at the API: what it allocates through WebGPU (buffers and textures,
 * less those destroyed) or WebGL (buffers, textures and renderbuffers, as they are given their storage, less those
 * deleted). The same rule for every engine; installed before the engine is made. Textures counted with their mip
 * levels and samples, compressed ones at their block size. The canvas's own buffers are left out, but for a WebGL
 * canvas drawn multisampled: its samples are counted, as an engine drawing multisampled into its own targets is.
 */

let bytes = 0;

/** The bytes held now */
export const gpuBytes = (): number => bytes;

/** Bytes a texel of a WebGPU format (a block's per texel for the compressed ones) */
const texelBytes = (format: string): number => {
  if (/^(bc1|bc4|etc2-rgb8|etc2-rgb8a1|eac-r11)/.test(format)) return 0.5;
  if (/^(bc|etc2|eac|astc)/.test(format)) return 1;
  if (/^(r8|stencil8)/.test(format)) return 1;
  if (/^(rg8|r16|depth16)/.test(format)) return 2;
  if (/^(rgba8|bgra8|rg16|r32|depth24|depth32float$|rgb10a2|rg11b10|rgb9e5)/.test(format)) return 4;
  if (/^(rgba16|rg32|depth32float-stencil8)/.test(format)) return 8;
  if (/^rgba32/.test(format)) return 16;

  return 4;
};

/** The texels of a texture of `levels` mip levels from `width` × `height` × `layers` (2D layers, no 3D depth halving) */
const texels = (width: number, height: number, layers: number, levels: number): number =>
  Array.from({ length: levels }, (_, l) => Math.max(1, width >> l) * Math.max(1, height >> l)).reduce(
    (sum, n) => sum + n,
    0,
  ) * layers;

/** WebGPU: the buffers' and textures' sizes as they are made, taken back as they are destroyed */
const countWebGpu = (): void => {
  if (typeof GPUDevice === 'undefined') return;

  const sizes = new WeakMap<object, number>();
  const device = GPUDevice.prototype;
  const createBuffer = device.createBuffer;
  const createTexture = device.createTexture;
  const destroyBuffer = GPUBuffer.prototype.destroy;
  const destroyTexture = GPUTexture.prototype.destroy;
  const hold = (object: object, size: number) => {
    sizes.set(object, size);
    bytes += size;
  };
  const release = (object: object) => {
    bytes -= sizes.get(object) ?? 0;
    sizes.delete(object);
  };

  device.createBuffer = function (this: GPUDevice, descriptor: GPUBufferDescriptor) {
    const buffer = createBuffer.call(this, descriptor);

    hold(buffer, descriptor.size);

    return buffer;
  };
  device.createTexture = function (this: GPUDevice, descriptor: GPUTextureDescriptor) {
    const texture = createTexture.call(this, descriptor);
    const size = descriptor.size;
    const [width, height = 1, layers = 1] = Array.isArray(size)
      ? (size as number[])
      : [
          (size as GPUExtent3DDict).width,
          (size as GPUExtent3DDict).height ?? 1,
          (size as GPUExtent3DDict).depthOrArrayLayers ?? 1,
        ];

    hold(
      texture,
      texels(width ?? 1, height, layers, descriptor.mipLevelCount ?? 1) *
        texelBytes(descriptor.format) *
        (descriptor.sampleCount ?? 1),
    );

    return texture;
  };
  GPUBuffer.prototype.destroy = function (this: GPUBuffer) {
    release(this);
    destroyBuffer.call(this);
  };
  GPUTexture.prototype.destroy = function (this: GPUTexture) {
    release(this);
    destroyTexture.call(this);
  };
};

/** Bytes a texel of WebGL's compressed formats (a block's per texel), as `texelBytes` counts WebGPU's: their storage
 * given by `texStorage2D` as well as by `compressedTexImage2D` */
const compressedTexelBytes = new Map<number, number>([
  // S3TC (BC1, BC2, BC3) and their sRGB
  [0x83f0, 0.5],
  [0x83f1, 0.5],
  [0x8c4c, 0.5],
  [0x8c4d, 0.5],
  [0x83f2, 1],
  [0x83f3, 1],
  [0x8c4e, 1],
  [0x8c4f, 1],
  // RGTC (BC4, BC5), BPTC (BC6H, BC7)
  [0x8dbb, 0.5],
  [0x8dbc, 0.5],
  [0x8dbd, 1],
  [0x8dbe, 1],
  [0x8e8c, 1],
  [0x8e8d, 1],
  [0x8e8e, 1],
  [0x8e8f, 1],
  // ETC2 and EAC
  [0x9270, 0.5],
  [0x9271, 0.5],
  [0x9272, 1],
  [0x9273, 1],
  [0x9274, 0.5],
  [0x9275, 0.5],
  [0x9276, 0.5],
  [0x9277, 0.5],
  [0x9278, 1],
  [0x9279, 1],
  // ETC1
  [0x8d64, 0.5],
  // ASTC 4×4
  [0x93b0, 1],
  [0x93d0, 1],
]);

/** Bytes a texel of a WebGL sized internal format, or of an unsized format and type */
const glTexelBytes = (gl: WebGL2RenderingContext, internal: number, format?: number, type?: number): number => {
  const sized: Record<number, number> = {
    [gl.R8]: 1,
    [gl.RG8]: 2,
    [gl.RGB8]: 4,
    [gl.RGBA8]: 4,
    [gl.SRGB8_ALPHA8]: 4,
    [gl.R16F]: 2,
    [gl.RG16F]: 4,
    [gl.RGBA16F]: 8,
    [gl.R32F]: 4,
    [gl.RG32F]: 8,
    [gl.RGBA32F]: 16,
    [gl.R32UI]: 4,
    [gl.RGBA32UI]: 16,
    [gl.DEPTH_COMPONENT16]: 2,
    [gl.DEPTH_COMPONENT24]: 4,
    [gl.DEPTH_COMPONENT32F]: 4,
    [gl.DEPTH24_STENCIL8]: 4,
    [gl.DEPTH32F_STENCIL8]: 8,
  };
  const known = sized[internal] ?? compressedTexelBytes.get(internal);

  if (known !== undefined) return known;

  const channels: Record<number, number> = { [gl.RED]: 1, [gl.ALPHA]: 1, [gl.LUMINANCE]: 1, [gl.RG]: 2 };
  const channel: Record<number, number> = { [gl.FLOAT]: 4, [gl.HALF_FLOAT]: 2 };

  return (channels[format ?? 0] ?? 4) * (channel[type ?? 0] ?? 1);
};

/** The first level of a WebGL texture (of a face of a cube map), from which `generateMipmap` makes the others */
interface FirstLevel {
  width: number;
  height: number;
  depth: number;
  texelBytes: number;
}

/** WebGL: each object's storage as it is given, by the object bound where the call applies; taken back as deleted */
const countWebGl = (): void => {
  const gl = WebGL2RenderingContext.prototype;
  const sizes = new WeakMap<object, Map<string, number>>();
  /** The textures' first levels, by target (a cube map's faces have one each) */
  const firstLevels = new WeakMap<object, Map<number, FirstLevel>>();
  /** The objects bound, by `unit:target` for the textures, by target for the buffers and renderbuffers */
  const bound = new WeakMap<WebGL2RenderingContext, Map<string, object | null>>();
  const units = new WeakMap<WebGL2RenderingContext, number>();
  const elements = new WeakMap<object, object | null>();
  const binding = (context: WebGL2RenderingContext) => {
    const found = bound.get(context);

    if (found) return found;

    const made = new Map<string, object | null>();

    bound.set(context, made);

    return made;
  };
  const set = (object: object | null | undefined, key: string, size: number) => {
    if (!object) return;

    const parts = sizes.get(object) ?? new Map<string, number>();

    bytes += size - (parts.get(key) ?? 0);
    parts.set(key, size);
    sizes.set(object, parts);
  };
  /** An image given to a level of a texture; its first one kept for `generateMipmap` */
  const setLevel = (object: object | null | undefined, target: number, level: number, image: FirstLevel) => {
    if (!object) return;
    set(object, `${target}:${level}`, image.width * image.height * image.depth * image.texelBytes);
    if (level !== 0) return;

    const levels = firstLevels.get(object) ?? new Map<number, FirstLevel>();

    levels.set(target, image);
    firstLevels.set(object, levels);
  };
  const drop = (object: object | null) => {
    if (!object) return;
    bytes -= [...(sizes.get(object)?.values() ?? [])].reduce((sum, n) => sum + n, 0);
    sizes.delete(object);
  };
  // A cube map's faces are bound as the cube map
  const textureTarget = (context: WebGL2RenderingContext, target: number) =>
    target >= context.TEXTURE_CUBE_MAP_POSITIVE_X && target <= context.TEXTURE_CUBE_MAP_NEGATIVE_Z
      ? context.TEXTURE_CUBE_MAP
      : target;
  const texture = (context: WebGL2RenderingContext, target: number) =>
    binding(context).get(`${units.get(context) ?? 0}:${textureTarget(context, target)}`);
  const wrap = <K extends keyof WebGL2RenderingContext>(
    name: K,
    after: (context: WebGL2RenderingContext, args: unknown[], result: unknown) => void,
  ) => {
    const call = gl[name] as unknown as (...args: unknown[]) => unknown;

    (gl as unknown as Record<string, unknown>)[name] = function (this: WebGL2RenderingContext, ...args: unknown[]) {
      const result = call.apply(this, args);

      after(this, args, result);

      return result;
    };
  };

  wrap('activeTexture', (c, [unit]) => units.set(c, (unit as number) - c.TEXTURE0));
  wrap('bindTexture', (c, [target, t]) =>
    binding(c).set(`${units.get(c) ?? 0}:${target as number}`, (t as object) ?? null),
  );
  wrap('bindBuffer', (c, [target, b]) => {
    binding(c).set(`buffer:${target as number}`, (b as object) ?? null);
    if (target === c.ELEMENT_ARRAY_BUFFER) {
      const vao = binding(c).get('vao');

      if (vao) elements.set(vao, (b as object) ?? null);
    }
  });
  // The elements' buffer is the vertex array's
  wrap('bindVertexArray', (c, [vao]) => {
    binding(c).set('vao', (vao as object) ?? null);
    binding(c).set(`buffer:${c.ELEMENT_ARRAY_BUFFER}`, vao ? (elements.get(vao as object) ?? null) : null);
  });
  wrap('bindRenderbuffer', (c, [, r]) => binding(c).set('renderbuffer', (r as object) ?? null));
  wrap('bufferData', (c, [target, data]) => {
    const size = typeof data === 'number' ? data : ((data as ArrayBufferView | null)?.byteLength ?? 0);

    set(binding(c).get(`buffer:${target as number}`), 'data', size);
  });
  wrap('texImage2D', (c, args) => {
    const [target, level, internal] = args as number[];
    // (target, level, internal, width, height, border, format, type, pixels): 8 arguments or more; the image form
    // (target, level, internal, format, type, source) has 6, its format and type numbers too
    const sized = args.length >= 8;
    const source = args.at(-1) as { width?: number; height?: number } | null;
    const width = sized ? (args[3] as number) : (source?.width ?? 0);
    const height = sized ? (args[4] as number) : (source?.height ?? 0);
    const [format, type] = (sized ? args.slice(6, 8) : args.slice(3, 5)) as number[];

    setLevel(texture(c, target ?? 0), target ?? 0, level ?? 0, {
      width,
      height,
      depth: 1,
      texelBytes: glTexelBytes(c, internal ?? 0, format, type),
    });
  });
  wrap('texImage3D', (c, args) => {
    const [target, level, internal, width, height, depth, , format, type] = args as number[];

    setLevel(texture(c, target ?? 0), target ?? 0, level ?? 0, {
      width: width ?? 0,
      height: height ?? 0,
      depth: depth ?? 1,
      texelBytes: glTexelBytes(c, internal ?? 0, format, type),
    });
  });
  // The levels it makes, down to one texel. Storage given with its levels (`texStorage2D`) is counted already: it has no
  // first level here
  wrap('generateMipmap', (c, [target]) => {
    const made = texture(c, target as number);

    if (!made) return;
    firstLevels.get(made)?.forEach(({ width, height, depth, texelBytes }, face) => {
      // A 3D texture's depth is halved too, an array keeps its layers
      const volume = face === c.TEXTURE_3D;
      const levels = Math.floor(Math.log2(Math.max(width, height, volume ? depth : 1, 1)));

      Array.from({ length: levels }, (_, i) => i + 1).forEach((level) => {
        const layers = volume ? Math.max(1, depth >> level) : depth;

        set(made, `${face}:${level}`, texels(width >> level, height >> level, layers, 1) * texelBytes);
      });
    });
  });
  wrap('texStorage2D', (c, [target, levels, internal, width, height]) => {
    const faces = target === c.TEXTURE_CUBE_MAP ? 6 : 1;

    set(
      texture(c, target as number),
      'storage',
      texels(width as number, height as number, faces, levels as number) * glTexelBytes(c, internal as number),
    );
  });
  wrap('texStorage3D', (c, [target, levels, internal, width, height, depth]) =>
    set(
      texture(c, target as number),
      'storage',
      texels(width as number, height as number, depth as number, levels as number) *
        glTexelBytes(c, internal as number),
    ),
  );
  wrap('compressedTexImage2D', (c, args) => {
    const data = args.at(-1);

    set(texture(c, args[0] as number), `${args[0]}:${args[1]}`, ArrayBuffer.isView(data) ? data.byteLength : 0);
  });
  wrap('renderbufferStorage', (c, [, internal, width, height]) =>
    set(
      binding(c).get('renderbuffer'),
      'storage',
      (width as number) * (height as number) * glTexelBytes(c, internal as number),
    ),
  );
  wrap('renderbufferStorageMultisample', (c, [, samples, internal, width, height]) =>
    set(
      binding(c).get('renderbuffer'),
      'storage',
      (samples as number) * (width as number) * (height as number) * glTexelBytes(c, internal as number),
    ),
  );
  wrap('deleteBuffer', (_, [b]) => drop((b as object) ?? null));
  wrap('deleteTexture', (_, [t]) => drop((t as object) ?? null));
  wrap('deleteRenderbuffer', (_, [r]) => drop((r as object) ?? null));
};

/** A WebGL canvas drawn multisampled: its samples' color and depth, as of its size when asked */
const canvasSamples = (): number =>
  [...document.querySelectorAll('canvas')].reduce((sum, canvas) => {
    const context = canvas.getContext('webgl2');
    const samples = context?.getContextAttributes()?.antialias ? 4 : 0;

    return sum + (context ? samples * context.drawingBufferWidth * context.drawingBufferHeight * 8 : 0);
  }, 0);

/** Counts from now on: call before the engine is made */
export const countGpuMemory = (): void => {
  countWebGpu();
  countWebGl();
};

/** The GPU memory held now, MB: the engine's allocations and a WebGL canvas's samples; undefined when no allocation was
 * seen (an engine drawing from a worker), which is not 0 */
export const gpuMb = (): number | undefined =>
  bytes > 0 ? Math.round((bytes + canvasSamples()) / 1048576) : undefined;
