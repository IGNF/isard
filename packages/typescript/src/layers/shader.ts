/** A shader layer: the page's geometry drawn with its own WGSL, through the engine (WebGPU and the WebGL2 fallback) */

import { bytesOf, type GroundTexture, type GroundUniform, uniformOf } from '../relief/ground.ts';
import type { LayerHost, LonLat, Placement } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { Layer } from './layers.ts';

/** An attribute of a shader layer's vertices: `size` numbers a vertex (`f32`, `vec2f`, `vec3f`, `vec4f` in
 * `Vertex`), or an instance (`instanced`) */
export interface ShaderAttribute {
  data: ArrayLike<number>;
  size: 1 | 2 | 3 | 4;
  instanced?: boolean;
}

export interface ShaderLayerOptions extends Placement {
  /**
   * WGSL defining `@vertex fn vertex(v: Vertex) -> …` and `@fragment fn fragment(…) -> @location(0) vec4f`. Before it
   * come:
   *
   * - `struct Vertex`: the `attributes` by their names, in their order, then `vertex_index` and `instance_index`;
   * - `isard_clip(p: vec3f) -> vec4f`: the clip position of a point of the frame at `anchor` (metres east, north,
   *   up), exact at any zoom, in the view drawn (the camera's, or the sun's for the shadows of a `solid` layer);
   *   `isard.size` the canvas (device pixels), `isard.time` (seconds), `isard.pixel_ratio`, `isard.zoom`;
   * - `isard_color(color: vec4f, feature: u32) -> vec4f`: what `fragment` returns, the color (alpha not
   *   premultiplied), or in the picking pass its feature's (a hit's `index`);
   * - the `uniforms` (`u.<name>`) and `textures` (globals by their names, `isard_linear` and `isard_nearest`) as a
   *   ground layer's; the view's WGSL (`view`).
   *
   * Names starting with `isard_` are the engine's. Errors are reported in the console and the layer left out.
   */
  code: string;
  /** The origin of the local frame */
  anchor: LonLat;
  /** Its altitude, metres above the ellipsoid as the relief is drawn (times its exaggeration; default 0) */
  altitude?: number;
  /** The vertices' attributes (8 at most) */
  attributes?: Record<string, ShaderAttribute>;
  /** The vertices of each primitive by their index; none: in their order */
  indices?: ArrayLike<number>;
  /** Vertices drawn when no attribute or index gives them (made in `vertex` from `vertex_index`) */
  vertices?: number;
  /** Instances drawn (default as many as the instanced attributes hold, else one) */
  instances?: number;
  /** Default `'triangles'` */
  topology?: 'triangles' | 'triangle-strip' | 'lines' | 'line-strip' | 'points';
  /** Over what is behind by their alpha (`'alpha'`, the default), added to it (`'additive'`), or replacing it
   * (`'opaque'`) */
  blend?: 'alpha' | 'additive' | 'opaque';
  /** Solid: hides what is drawn after it, casts the sun's shadows, hides the labels behind it, stands under the
   * pointer (`surfaceAt`) and in the viewshed (default: opaque only). Always hidden by what stands before it */
  solid?: boolean;
  /** Its back faces left out: the triangles clockwise on screen (default false) */
  cull?: boolean;
  /** Picked (`pickFeature`, the hover), as its feature `isard_color` gives (default false) */
  pickable?: boolean;
  uniforms?: Record<string, GroundUniform>;
  textures?: Record<string, GroundTexture>;
}

/** The page's geometry drawn with its WGSL among the layers (see `ShaderLayerOptions`) */
export class ShaderLayer extends Layer {
  private readonly attributes = new Map<string, ShaderAttribute>();
  private readonly textures = new Map<string, GroundTexture>();
  private readonly uniforms = new Map<string, { type: string; values: number[] }>();
  private indices: ArrayLike<number> | undefined;
  private counts: { vertices?: number | undefined; instances?: number | undefined };
  private anchor: [LonLat, number];
  private visible = true;

  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: ShaderLayerOptions,
  ) {
    super(map);
    Object.entries(options.attributes ?? {}).forEach(([name, attribute]) => {
      this.attributes.set(name, attribute);
    });
    Object.entries(options.textures ?? {}).forEach(([name, texture]) => {
      this.textures.set(name, texture);
    });
    Object.entries(options.uniforms ?? {}).forEach(([name, uniform]) => {
      this.uniforms.set(name, uniformOf(uniform));
    });
    this.indices = options.indices;
    this.counts = { vertices: options.vertices, instances: options.instances };
    this.anchor = [options.anchor, options.altitude ?? 0];
  }

  /** Creates or replaces an attribute; a new name or a new size makes the shader again */
  setAttribute(name: string, attribute: ShaderAttribute): void {
    this.attributes.set(name, attribute);
    sendAttribute(this.map.engine, this.id, name, attribute);
    this.map.requestRender();
  }

  /** The vertices of each primitive by their index; undefined: in their order */
  setIndices(indices: ArrayLike<number> | undefined): void {
    this.indices = indices;
    this.map.engine.setShaderIndices(this.id, indices && Uint32Array.from(indices));
    this.map.requestRender();
  }

  /** The vertices and instances drawn; undefined: as many as the attributes hold */
  setCounts(counts: { vertices?: number | undefined; instances?: number | undefined }): void {
    this.counts = counts;
    this.map.engine.setShaderCounts(this.id, counts.vertices, counts.instances);
    this.map.requestRender();
  }

  /** Moves the origin of the local frame */
  setAnchor(anchor: LonLat, altitude = 0): void {
    this.anchor = [anchor, altitude];
    this.map.engine.setShaderAnchor(this.id, anchor[0], anchor[1], altitude);
    this.map.requestRender();
  }

  /** A uniform declared in `uniforms`: a number, or numbers for vectors and matrices (column major) */
  setUniform(name: string, value: number | readonly number[]): void {
    const uniform = this.uniforms.get(name);

    if (!uniform) throw new Error(`isard: no uniform ${name} declared for this shader layer`);

    const values = [value].flat();

    this.uniforms.set(name, { ...uniform, values });
    this.map.engine.setShaderUniform(this.id, name, Float64Array.from(values));
    this.map.requestRender();
  }

  /** Creates or replaces texture `name` */
  setTexture(name: string, texture: GroundTexture): void {
    this.textures.set(name, texture);
    sendTexture(this.map.engine, this.id, name, texture);
    this.map.requestRender();
  }

  /** Replaces a region of a texture, as `GroundLayer.updateTexture` */
  updateTexture(
    name: string,
    data: ArrayBufferView,
    region: { x?: number; y?: number; layer?: number; width: number; height: number },
  ): void {
    const { x = 0, y = 0, layer = 0, width, height } = region;

    this.map.engine.updateShaderTexture(this.id, name, x, y, layer, width, height, bytesOf(data));
    this.map.requestRender();
  }

  setVisible(visible: boolean): void {
    this.visible = visible;
    this.map.engine.setShaderVisible(this.id, visible);
    this.map.requestRender();
  }

  /** @internal */
  protected create(engine: Engine): number {
    const { code, topology = 'triangles', blend = 'alpha', cull = false, pickable = false } = this.options;
    const [[lon, lat], altitude] = this.anchor;
    const id = engine.addShaderLayer(
      code,
      [...this.uniforms.keys()],
      [...this.uniforms.values()].map(({ type }) => type),
      lon,
      lat,
      altitude,
      topology,
      blend,
      this.options.solid ?? blend === 'opaque',
      cull,
      pickable,
    );

    this.attributes.forEach((attribute, name) => {
      sendAttribute(engine, id, name, attribute);
    });
    this.textures.forEach((texture, name) => {
      sendTexture(engine, id, name, texture);
    });
    this.uniforms.forEach(({ values }, name) => {
      engine.setShaderUniform(id, name, Float64Array.from(values));
    });
    engine.setShaderIndices(id, this.indices && Uint32Array.from(this.indices));
    engine.setShaderCounts(id, this.counts.vertices, this.counts.instances);
    engine.setShaderVisible(id, this.visible);

    return id;
  }
}

const sendAttribute = (
  engine: Engine,
  id: number,
  name: string,
  { data, size, instanced = false }: ShaderAttribute,
) => {
  engine.setShaderAttribute(id, name, data instanceof Float32Array ? data : Float32Array.from(data), size, instanced);
};

const sendTexture = (engine: Engine, id: number, name: string, t: GroundTexture) => {
  engine.setShaderTexture(id, name, t.format, t.width, t.height, t.depth ?? 0, t.data && bytesOf(t.data));
};
