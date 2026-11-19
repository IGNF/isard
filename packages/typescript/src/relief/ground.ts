/** A ground shader as a layer: the page's WGSL over the ground, its uniforms and textures */

import { Layer } from '../layers/layers.ts';
import type { LayerHost, LonLat, Placement } from '../types.ts';
import { toMercator } from '../util/geo.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A texture of a ground layer (see `GroundLayer`): a global of its name in the shader, `texture_2d<f32>` (or
 * `<u32>`, `<i32>` for the integer formats, `texture_2d_array` with `depth`), read with `textureLoad` or sampled with
 * `isard_linear` (`r8`, `rgba8` only) or `isard_nearest` */
export interface GroundTexture {
  /** `r8`, `r8ui`, `r16ui`, `r16i`, `r32ui`, `r32f`, `rg16ui`, `rg32f`, `rgba8`, `rgba8ui`, `rgba16ui`, `rgba32f` */
  format: string;
  width: number;
  height: number;
  /** Layers of a 2D array; 0 or undefined: a 2D texture */
  depth?: number;
  /** Texels row after row (layer after layer), any typed array; undefined: left empty */
  data?: ArrayBufferView;
}

/** A uniform of a ground layer: a number (`f32`), 2 to 4 numbers (`vec2f`…`vec4f`), 9 or 16 (`mat3x3f`,
 * `mat4x4f`, column major), or its WGSL type and value (`{ type: 'u32', value: 3 }`, `vec2i`, `mat2x2f`…) */
export type GroundUniform = number | readonly number[] | { type: string; value: number | readonly number[] };

/** The WGSL type of a uniform given by its numbers */
const typeOf = (values: readonly number[]): string => {
  const types: Record<number, string> = { 1: 'f32', 2: 'vec2f', 3: 'vec3f', 4: 'vec4f', 9: 'mat3x3f', 16: 'mat4x4f' };
  const type = types[values.length];

  if (!type) throw new Error(`isard: a ground uniform of ${values.length} numbers needs its type`);

  return type;
};

/** @internal A uniform's WGSL type and numbers */
export const uniformOf = (uniform: GroundUniform): { type: string; values: number[] } => {
  if (typeof uniform === 'number' || Array.isArray(uniform)) {
    const values = [uniform].flat();

    return { type: typeOf(values), values };
  }
  if ('type' in uniform) return { type: uniform.type, values: [uniform.value].flat() };

  throw new Error('isard: a ground uniform is numbers or { type, value }');
};

export interface GroundOptions extends Placement {
  /**
   * WGSL defining `fn ground(offset: vec2f) -> vec4f`: the color of the ground (premultiplied alpha, 0 for nothing) at
   * `offset`, the Mercator offset of the pixel from `anchor` (times `ISARD_CIRCUMFERENCE`: metres of EPSG:3857), exact
   * to the millimetre at any zoom. Its uniforms (`uniforms`) are read as `u.<name>`, its textures (`textures`) by their
   * names; also there: `isard.zoom`, `isard.pixel_ratio`. Derivatives (`fwidth`, `textureSample`) before any branch
   * that depends on the pixel (WGSL's uniformity)
   */
  code: string;
  /** Where the offsets are taken from */
  anchor: LonLat;
  /** Box it shows in, `[west, south, east, north]` (default the world): only the ground there is drawn again */
  bounds?: [west: number, south: number, east: number, north: number];
  textures?: Record<string, GroundTexture>;
  /** Declared once, with their types: `setUniform` changes their values */
  uniforms?: Record<string, GroundUniform>;
}

/** @internal The bytes of a typed array */
export const bytesOf = (data: ArrayBufferView) => new Uint8Array(data.buffer, data.byteOffset, data.byteLength);

/** The application's fragment shader run over the ground, draped on the relief (water depth, heat maps…) */
export class GroundLayer extends Layer {
  private readonly textures = new Map<string, GroundTexture>();
  private readonly uniforms = new Map<string, { type: string; values: number[] }>();
  private visible = true;

  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: GroundOptions,
  ) {
    super(map);
    Object.entries(options.textures ?? {}).forEach(([name, texture]) => {
      this.textures.set(name, texture);
    });
    Object.entries(options.uniforms ?? {}).forEach(([name, uniform]) => {
      this.uniforms.set(name, uniformOf(uniform));
    });
  }

  /** Creates or replaces a texture of the code's sampler `name` */
  setTexture(name: string, texture: GroundTexture): void {
    this.textures.set(name, texture);
    this.sendTexture(this.map.engine, this.id, name, texture);
    this.map.requestRender();
  }

  /**
   * Replaces a region of a texture: `data` holds `width` × `height` texels for (`x`, `y`) of `layer` (2D arrays).
   * Keep the texture's own `data` up to date too if it must survive the GPU lost (`GeoMap`'s engine made again).
   */
  updateTexture(
    name: string,
    data: ArrayBufferView,
    region: { x?: number; y?: number; layer?: number; width: number; height: number },
  ): void {
    const { x = 0, y = 0, layer = 0, width, height } = region;

    this.map.engine.updateGroundTexture(this.id, name, x, y, layer, width, height, bytesOf(data));
    this.map.requestRender();
  }

  /** A uniform declared in `uniforms`: a number, or numbers for vectors and matrices (column major) */
  setUniform(name: string, value: number | readonly number[]): void {
    const uniform = this.uniforms.get(name);

    if (!uniform) throw new Error(`isard: no uniform ${name} declared for this ground layer`);

    const values = [value].flat();

    this.uniforms.set(name, { ...uniform, values });
    this.map.engine.setGroundUniform(this.id, name, Float64Array.from(values));
    this.map.requestRender();
  }

  setBounds(bounds: [west: number, south: number, east: number, north: number]): void {
    this.options.bounds = bounds;
    this.map.engine.setGroundBounds(this.id, ...mercatorBox(bounds));
    this.map.requestRender();
  }

  setVisible(visible: boolean): void {
    this.visible = visible;
    this.map.engine.setGroundVisible(this.id, visible);
    this.map.requestRender();
  }

  private sendTexture(engine: Engine, id: number, name: string, t: GroundTexture): void {
    const data = t.data && bytesOf(t.data);

    engine.setGroundTexture(id, name, t.format, t.width, t.height, t.depth ?? 0, data);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const [ax, ay] = toMercator(this.options.anchor);
    const id = engine.addGround(
      this.options.code,
      [...this.uniforms.keys()],
      [...this.uniforms.values()].map(({ type }) => type),
      ax,
      ay,
      ...mercatorBox(this.options.bounds ?? [-180, -85.06, 180, 85.06]),
    );

    this.textures.forEach((texture, name) => {
      this.sendTexture(engine, id, name, texture);
    });
    this.uniforms.forEach(({ values }, name) => {
      engine.setGroundUniform(id, name, Float64Array.from(values));
    });
    engine.setGroundVisible(id, this.visible);

    return id;
  }
}

/** A lon/lat box to Mercator min x, min y, max x, max y (y towards the south) */
const mercatorBox = ([west, south, east, north]: [number, number, number, number]): [
  number,
  number,
  number,
  number,
] => {
  const [x0, y1] = toMercator([west, south]);
  const [x1, y0] = toMercator([east, north]);

  return [x0, y0, x1, y1];
};
