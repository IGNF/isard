/** A ground shader as a layer: the page's fragment shader over the ground, its uniforms and textures */

import type { LayerHost, LonLat, Placement } from '../types.ts';
import { toMercator } from '../util/geo.ts';
import type { Engine } from '../wasm/isard.js';
import { Layer } from './layers.ts';

/** A texture of a ground layer (see `GroundLayer`) */
export interface GroundTexture {
  /** `r8`, `r8ui`, `r16ui`, `r16i`, `r32ui`, `r32f`, `rg16ui`, `rg32f`, `rgba8`, `rgba8ui`, `rgba16ui`, `rgba32f`:
   * integer formats are read with `usampler2D` / `isampler2D` and `texelFetch` */
  format: string;
  width: number;
  height: number;
  /** Layers of a 2D array (`sampler2DArray`, `usampler2DArray`…); 0 or undefined: a 2D texture */
  depth?: number;
  /** Linear filtering (non-integer formats); default nearest */
  linear?: boolean;
  /** Texels row after row (layer after layer), any typed array; undefined: left empty */
  data?: ArrayBufferView;
}

export interface GroundOptions extends Placement {
  /**
   * GLSL ES 3.0 defining `vec4 ground(vec2 offset)`: the color of the ground (premultiplied alpha, 0 for nothing) at
   * `offset`, the Mercator offset of the pixel from `anchor` (times `ISARD_CIRCUMFERENCE`: metres of EPSG:3857), exact to
   * the millimetre at any zoom. The code declares its own uniforms and samplers; also there: `u_zoom`,
   * `u_pixel_ratio`
   */
  code: string;
  /** Where the offsets are taken from */
  anchor: LonLat;
  /** Box it shows in, `[west, south, east, north]` (default the world): only the ground there is drawn again */
  bounds?: [west: number, south: number, east: number, north: number];
  textures?: Record<string, GroundTexture>;
  uniforms?: Record<string, number | readonly number[]>;
}

const bytesOf = (data: ArrayBufferView) => new Uint8Array(data.buffer, data.byteOffset, data.byteLength);

/** The application's fragment shader run over the ground, draped on the relief (water depth, heat maps…) */
export class GroundLayer extends Layer {
  private readonly textures = new Map<string, GroundTexture>();
  private readonly uniforms = new Map<string, number[]>();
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
    Object.entries(options.uniforms ?? {}).forEach(([name, value]) => {
      this.uniforms.set(name, [value].flat());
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
   * Keep the texture's own `data` up to date too if it must survive a WebGL context loss.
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

  /** A uniform of the code: a number, or numbers for vectors, arrays and matrices (column major) */
  setUniform(name: string, value: number | readonly number[]): void {
    const values = [value].flat();

    this.uniforms.set(name, values);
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

    engine.setGroundTexture(id, name, t.format, t.width, t.height, t.depth ?? 0, t.linear ?? false, data);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const [ax, ay] = toMercator(this.options.anchor);
    const id = engine.addGround(
      this.options.code,
      ax,
      ay,
      ...mercatorBox(this.options.bounds ?? [-180, -85.06, 180, 85.06]),
    );

    this.textures.forEach((texture, name) => {
      this.sendTexture(engine, id, name, texture);
    });
    this.uniforms.forEach((values, name) => {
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
