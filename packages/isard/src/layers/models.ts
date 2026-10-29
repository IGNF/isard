/** glTF models drawn at many positions as a layer: their instances, their glow, their highlight */

import type { Engine } from '../engine-type.ts';
import type { LayerHost, LonLat, Placement } from '../types.ts';
import { parseColor } from '../util/color.ts';
import { Layer } from './layers.ts';

/** Where and how a model stands */
export interface ModelInstance {
  lonLat: LonLat;
  /** Metres above the ground (or above the ellipsoid, `altitudeReference: 'sea'`); 0 by default */
  altitude?: number;
  /** Degrees clockwise from the north of the model's front (glTF +Z); 0 by default */
  heading?: number;
  /** Degrees, nose up */
  pitch?: number;
  /** Degrees, right side down */
  roll?: number;
  /** 1 by default: the model's metres */
  scale?: number;
}

export interface ModelOptions extends Placement {
  /** URL of a glTF binary (`.glb`): meshes, textures, Draco, meshopt, KTX2, as in 3D Tiles; or its bytes (`data`) */
  url?: string;
  data?: ArrayBuffer | ArrayBufferView<ArrayBuffer>;
  instances: readonly ModelInstance[];
  /** What the altitudes are above: `'ground'` (the relief, the default) or `'sea'` (the ellipsoid) */
  altitudeReference?: 'ground' | 'sea';
}

/** The numbers of instances for the engine: longitude, latitude, altitude, heading, pitch, roll, scale */
const instanceNumbers = (instances: readonly ModelInstance[]): Float64Array => {
  const out = new Float64Array(instances.length * 7);

  instances.forEach(({ lonLat, altitude = 0, heading = 0, pitch = 0, roll = 0, scale = 1 }, i) => {
    out.set([lonLat[0], lonLat[1], altitude, heading, pitch, roll, scale], i * 7);
  });

  return out;
};

/** A glTF model drawn at positions, in one instanced draw; `pickFeature` gives the instance's index */
export class ModelLayer extends Layer {
  private readonly url: string;
  /** The `blob:` URL of the page's bytes, revoked once the layer is gone */
  private readonly blob: string | undefined;
  private instances: Float64Array;
  /** Its glow at night (`setGlow`) */
  private glow: { from: number; color: string } | undefined;
  /** Its feature highlighted (`setHighlight`) */
  private highlight: { feature: number; color: string } | undefined;
  private ground: boolean;

  /** @internal */
  constructor(map: LayerHost, options: ModelOptions) {
    super(map);

    const { url, data } = options;

    if (data) {
      this.blob = URL.createObjectURL(new Blob([data], { type: 'model/gltf-binary' }));
      this.url = this.blob;
    } else if (url) {
      // Against the page: the decoding workers fetch it, and a relative URL would be theirs
      const base = typeof document === 'undefined' ? undefined : document.baseURI;

      this.url = base ? new URL(url, base).href : url;
    } else {
      throw new Error('isard: a model needs a url or data');
    }
    this.instances = instanceNumbers(options.instances);
    this.ground = options.altitudeReference !== 'sea';
  }

  /** @internal The engine with 3D Tiles decodes and draws the models */
  override get needsFullEngine(): boolean {
    return true;
  }

  /** Replaces the instances (and what their altitudes are above, kept if not given) */
  setInstances(instances: readonly ModelInstance[], altitudeReference?: 'ground' | 'sea'): void {
    this.instances = instanceNumbers(instances);
    if (altitudeReference) this.ground = altitudeReference === 'ground';
    // Kept for its creation while the engine with 3D Tiles loads
    if (this.id < 0) return;
    this.map.engine.setModelInstances(this.id, this.instances, this.ground);
    this.map.requestRender();
  }

  /** Lights at night the part of the model from `from` metres above its foot (a street lamp's head) in a CSS color;
   * none without a color */
  setGlow(from: number, color?: string): void {
    this.glow = color === undefined ? undefined : { from, color };
    if (this.id < 0) return;
    this.sendGlow(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Highlights a feature of the model (an IFC model's element, `hit.index` of a pick) in a CSS color (amber by
   * default); none without a feature */
  setHighlight(feature?: number, color = '#ffb000'): void {
    this.highlight = feature === undefined ? undefined : { feature, color };
    if (this.id < 0) return;
    this.sendHighlight(this.map.engine, this.id);
    this.map.requestRender();
  }

  private sendHighlight(engine: Engine, id: number): void {
    const [r = 0, g = 0, b = 0] = this.highlight ? parseColor(this.highlight.color) : [];

    engine.setModelHighlight(id, this.highlight ? this.highlight.feature : Number.NaN, r, g, b);
  }

  private sendGlow(engine: Engine, id: number): void {
    const [r = 0, g = 0, b = 0] = this.glow ? parseColor(this.glow.color) : [];

    engine.setModelGlow(id, this.glow ? this.glow.from : Number.NaN, r, g, b);
  }

  /** @internal The instances as the engine takes them (`instanceNumbers`: seven numbers each), above the ground */
  setInstanceNumbers(numbers: Float64Array): void {
    this.instances = numbers;
    this.ground = true;
    if (this.id < 0) return;
    this.map.engine.setModelInstances(this.id, this.instances, this.ground);
    this.map.requestRender();
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal */
  override dispose(): void {
    if (this.blob) URL.revokeObjectURL(this.blob);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addModels(this.url, this.instances, this.ground);

    if (this.glow) this.sendGlow(engine, id);
    if (this.highlight) this.sendHighlight(engine, id);

    return id;
  }
}
