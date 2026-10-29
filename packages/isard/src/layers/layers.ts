/** The base of the handles of the layers added to a map: its id in the engine, created again after a context
 * loss with the same handle; its companions, its place, its removal */

import type { Engine } from '../engine-type.ts';
import type { LayerHost } from '../types.ts';

export abstract class Layer {
  #id = -1;

  /** @internal */
  protected readonly map: LayerHost;

  /** @internal */
  constructor(map: LayerHost) {
    this.map = map;
  }

  /** Id of the layer in the engine */
  get id(): number {
    return this.#id;
  }

  #ready: Promise<void> | undefined;

  /** Resolves once the map has drawn the layer, what it shows in view loaded (the map idle after it was added; a
   * layer waiting for the engine with 3D Tiles, once that one has drawn it) */
  get ready(): Promise<void> {
    this.#ready ??= (async () => {
      do await this.map.whenIdle();
      while (this.#id < 0 && this.needsFullEngine);
    })();

    return this.#ready;
  }

  /** @internal Creates the layer in an engine (again after a context loss); its id is -1 if that fails */
  attach(engine: Engine): void {
    this.#id = -1;
    this.#id = this.create(engine);
  }

  /** @internal Forgets its id in an engine that is gone (before the layers are created in a new one) */
  forgetEngine(): void {
    this.#id = -1;
  }

  /** @internal Sends what refers to other layers, once every layer of a new engine has its id */
  relink(_engine: Engine): void {}

  /** @internal The map's quality changed (`GeoMap.setQuality`): what it draws by it sent again */
  qualityChanged(): void {}

  /** @internal Drawn by the engine with 3D Tiles only (3D Tiles, models): on the core engine, it waits for that one */
  get needsFullEngine(): boolean {
    return false;
  }

  /** @internal The layer is removed or its map destroyed: frees what it holds outside the engine */
  dispose(): void {}

  /** @internal */
  protected abstract create(engine: Engine): number;

  /** @internal Layers drawn with this one, removed and moved with it (the conifers of a basemap's trees) */
  readonly companions: Layer[] = [];

  /** @internal What stops once the layer is removed (a vector tiles' layer following the view) */
  readonly whenRemoved: (() => void)[] = [];

  #removed = false;

  /** Whether the layer was removed (`remove`) */
  get removed(): boolean {
    return this.#removed;
  }

  remove(): void {
    // Not created yet: a 3D Tiles layer or a model waiting for the engine with 3D Tiles
    if (this.#id >= 0) this.map.engine.removeLayer(this.#id);
    this.#id = -1;
    this.#removed = true;
    this.map.detach(this);
    this.companions.forEach((c) => {
      c.remove();
    });
    this.whenRemoved.splice(0).forEach((stop) => {
      stop();
    });
    this.map.requestRender();
  }

  /** Moves the layer under `other`, or on top of every layer (above the labels of a vector basemap too) */
  moveBefore(other: Layer | undefined): void {
    this.map.moveLayer(this, other);
    this.companions.forEach((c) => {
      c.moveBefore(other);
    });
  }
}
