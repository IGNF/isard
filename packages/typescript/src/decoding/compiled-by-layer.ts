/** What the vector tiles module compiles for the tasks of each layer (a vector layer's style, a layer of placed
 * things' style layers), kept by the layer's key in the worker: compiled with the first task that needs it, freed when
 * the layer gives another or goes, and compiled again after a trap of the module (its former instance's objects went
 * with its memory) */

import { vectorTilesModule } from './vector-tiles-module.ts';

/** An object of the module, freed by hand (a wasm-bindgen class) */
interface Freed {
  free: () => void;
}

export class CompiledByLayer<Source, Compiled extends Freed> {
  private readonly layers = new Map<number, { source: Source; compiled?: { value: Compiled; instance: number } }>();

  /** `what`: its name in an error ("vector tile style"); `compile`: the module's object made of what a layer gave */
  constructor(
    private readonly what: string,
    private readonly compile: (source: Source) => Compiled,
  ) {}

  /** What the layer of key `key` gives from now on, in place of what it gave before; undefined: the layer is gone */
  set(key: number, source: Source | undefined): void {
    const compiled = this.layers.get(key)?.compiled;

    // An object of an instance a trap replaced went with that instance's memory
    if (compiled?.instance === vectorTilesModule.instance) compiled.value.free();
    if (source === undefined) this.layers.delete(key);
    else this.layers.set(key, { source });
  }

  /** What the layer of key `key` gave, compiled by the module's current instance */
  get(key: number): Compiled {
    const layer = this.layers.get(key);

    if (!layer) throw new Error(`isard: no ${this.what} ${key}`);
    if (layer.compiled?.instance === vectorTilesModule.instance) return layer.compiled.value;

    const value = this.compile(layer.source);

    layer.compiled = { value, instance: vectorTilesModule.instance };

    return value;
  }
}
