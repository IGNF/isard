/** The base of the handles of the layers added to a map: its id in the engine, kept as each class attaches itself
 * (`attach`), again after a device loss with the same handle; its companions, its place, its removal */

import type { Engine } from '../generated/wasm/isard_webgpu.js';
import type { Drape, LayerHost } from '../types.ts';

/** How often a layer's wait asks the engine again (`Layer.until`), ms: a few frames */
const WAIT_STEP_MS = 100;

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

  /** Resolves once the map has drawn the layer, what it shows in view loaded (the map idle after it was added); rejects
   * when the GPU was lost and no new device given: the map draws nothing more */
  get ready(): Promise<void> {
    this.#ready ??= this.map.whenIdle();

    return this.#ready;
  }

  /** @internal Creates the layer in an engine (again after a device loss): the engine call adding it, then
   * `attachedAs`, which keeps its id; -1 if that fails */
  abstract attach(engine: Engine): void;

  /** @internal The end of `attach`: sends the settings of the layer just added to the engine as `id`, then keeps that
   * id; it is taken off again if the engine refuses one */
  protected attachedAs(engine: Engine, id: number, sendSettings?: () => void): void {
    try {
      sendSettings?.();
      this.#id = id;
      if (!this.#groupVisible) engine.setLayerGroupVisible(id, false);
      this.afterAttach(engine);
    } catch (error) {
      this.#id = -1;
      engine.removeLayer(id);
      throw error;
    }
  }

  /** @internal What a layer does once it has its id in an engine, in each new one too (a video copies its frame) */
  protected afterAttach(_engine: Engine): void {}

  /** @internal Made again in its engine, in the place of the one there, which stays if its creation fails */
  protected recreate(): void {
    const old = this.#id;

    this.#id = -1;
    try {
      this.attach(this.map.engine);
    } catch (error) {
      this.#id = old;
      throw error;
    }
    this.map.replaceLayer(this, old);
  }

  /** The group it is made by is shown (`setGroupVisible`) */
  #groupVisible = true;

  /** @internal Shows or hides it with the group it is made by (`VectorTiles.setVisible`): drawn when both it and its
   * group are shown, its own visibility (`setVisible`) kept */
  setGroupVisible(visible: boolean): void {
    if (visible === this.#groupVisible) return;
    this.#groupVisible = visible;
    if (this.#id >= 0) this.map.engine.setLayerGroupVisible(this.#id, visible);
    this.map.requestRender();
  }

  /** @internal */
  protected get groupVisible(): boolean {
    return this.#groupVisible;
  }

  /** @internal Forgets its id in an engine that is gone (before the layers are created in a new one) */
  forgetEngine(): void {
    this.#id = -1;
  }

  /** @internal Sends what refers to other layers, once every layer of a new engine has its id */
  relink(_engine: Engine): void {}

  /** @internal The map's quality changed (`GeoMap.setQuality`): what it draws by it sent again */
  qualityChanged(): void {}

  /** @internal Whether `given` changes nothing of the values kept (`setStyle`): each one the number, the text or the
   * boolean kept already. No frame then, as MapLibre's `setPaintProperty`: a 'render' listener setting the same opacity
   * leaves the map at rest. A function, a list or an object is a change: what it reads or holds may be another now */
  protected unchanged(kept: object, given: object): boolean {
    const values = Object.entries(given) as [string, unknown][];

    return (
      values.length > 0 &&
      values.every(
        ([name, value]) =>
          name in kept && typeof value !== 'object' && typeof value !== 'function' && value === Reflect.get(kept, name),
      )
    );
  }

  /**
   * @internal Resolves with what `answer` reads once it is not undefined: asked at once, then every `WAIT_STEP_MS`
   * with a frame asked for in between (the engine's state moves on as it draws: a tileset read, tiles loaded). Rejected
   * once the layer is removed, or past `timeout` milliseconds (the error naming the method that waited, `called`)
   */
  protected async until<T>(answer: () => T | undefined, timeout: number, called: string): Promise<T> {
    const deadline = performance.now() + timeout;

    for (;;) {
      if (this.removed) throw new Error('isard: the layer was removed');

      const value = answer();

      if (value !== undefined) return value;
      if (performance.now() >= deadline) throw new Error(`isard: ${called} not done in ${timeout} ms`);
      this.map.requestRender();
      await new Promise((resolve) => setTimeout(resolve, WAIT_STEP_MS));
    }
  }

  /** Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept */
  abstract setVisible(visible: boolean): void;

  /** @internal The layer was shown or hidden: its companions with it, for a layer whose companions are more of itself (a
   * basemap's conifers with its trees) */
  protected visibilityChanged(visible: boolean): void {
    this.companions.forEach((c) => {
      c.setVisible(visible);
    });
  }

  /** @internal Layers drawn with this one, removed and moved with it (the conifers of a basemap's trees) */
  readonly companions: Layer[] = [];

  /** @internal The layer this one only works for, which the map's lists (`memory`, `report`) show in its place: the
   * vector layer whose tiles bring a basemap's labels alone (no vector layer of the same tiles to bring them) works for
   * their symbol layer */
  worksFor: Layer | undefined;

  /** @internal What stops, or is freed outside the engine, once the layer is removed or its map destroyed (a vector
   * tiles' layer following the view, a video playing): run by `end` */
  readonly whenRemoved: (() => void)[] = [];

  #removed = false;

  /** Whether the layer was removed (`remove`), or its map destroyed */
  get removed(): boolean {
    return this.#removed;
  }

  remove(): void {
    // No id: its creation failed, or the map waits for a new engine (the GPU lost)
    if (this.#id >= 0) this.map.engine.removeLayer(this.#id);
    this.#id = -1;
    this.#removed = true;
    this.map.detach(this);
    this.companions.forEach((c) => {
      c.remove();
    });
    this.end();
    this.map.requestRender();
  }

  /** @internal The layer's end, removed or its map destroyed: what it started stops, once */
  end(): void {
    this.#removed = true;
    this.whenRemoved.splice(0).forEach((stop) => {
      stop();
    });
  }

  /** @internal Its features by the numbers that answer a pick asked now, kept as they are: other data may come before
   * the answer. Undefined for a layer whose features are read when the answer comes (`featureAt`) */
  numbering(): ((index: number) => object | undefined) | undefined {
    return undefined;
  }

  /** @internal The layer and its companions, theirs too: what moves together */
  get group(): Layer[] {
    return [this, ...this.companions.flatMap((c) => c.group)];
  }

  /** Moves the layer under `other` (under what is drawn with it too), or on top of every layer (above the labels of a
   * vector basemap too); its companions keep their places around it */
  moveBefore(other: Layer | undefined): void {
    this.map.moveLayers(this.group, other);
  }
}

/** @internal The layers `option` names, checked: a layer's id in Python or in a description is not the layer */
export const layersGiven = (option: string, layers: readonly Layer[]): readonly Layer[] => {
  const other = layers.findIndex((layer) => typeof layer?.id !== 'number');

  if (other >= 0) {
    throw new TypeError(
      `isard: ${option}: the layers themselves expected (what add… returned), "${layers[other]}" given`,
    );
  }

  return layers;
};

/** @internal Sends the raster draped on 3D layer `id` (3D Tiles, extrusions): none until its raster is on the map */
export const sendDrape = (engine: Engine, id: number, drape: Drape | undefined): void => {
  const { raster, faces = 'up', opacity = 1 } = drape ?? {};

  engine.setDrape(id, raster && raster.id >= 0 ? raster.id : undefined, faces === 'all', opacity);
};
