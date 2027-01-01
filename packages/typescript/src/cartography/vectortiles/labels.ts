/**
 * The labels of a vector basemap (`VectorTiles.labels`): a symbol layer whose labels come with vector tiles the engine
 * streams, those of a vector layer of the basemap when one is free, else tiles of their own. They stand on the roofs
 * while the basemap raises its buildings, on the ground otherwise. The engine lists, shapes and places them; this file
 * chooses whose tiles bring them and tells the engine where they stand.
 */

import type { SymbolLayer } from '../../generated/cartography/symbols.ts';
import type { LabelsOptions } from '../../generated/types.ts';
import type { StyleLayer } from '../../style/style.ts';
import { VectorLayerBase } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';
import { type EngineStyle, keptLayers } from './style.ts';

/** Which of the style's symbol layers `layers`, the application's function, keeps (`keptLayers`). Its failure is
 * reported here */
const labelsKept = (all: readonly StyleLayer[], layers: (layer: StyleLayer) => boolean): Uint8Array => {
  try {
    return keptLayers(all, (l) => l.type === 'symbol' && layers(l));
  } catch (error) {
    console.warn("isard: a symbol layer's style", error);
    throw error;
  }
};

/** The style's labels, ready for the tiles: the style, and which of its layers are shown */
interface LabelsStyle {
  kept: Uint8Array;
  engineStyle: EngineStyle['engineStyle'];
}

/** Where the labels are: waiting for their style and their tiles, or brought by the tiles of `layer` (`own`: a layer
 * made for them alone, removed with them), on the roofs or on the ground */
type LabelsState =
  { name: 'waiting' } | { name: 'shown'; layer: VectorLayerBase; own: boolean; onRoofs: boolean } | { name: 'removed' };

export class BasemapLabels {
  private state: LabelsState = { name: 'waiting' };
  /** The style read, its sprites given to the map's icons: rejected if either fails */
  private readonly style: Promise<LabelsStyle>;
  /** A vector layer of the basemap already on the map: its tiles bring the labels too, each tile requested and cut once
   * for both (as MapLibre's layers share their source's tiles). Undefined without one, or once it is removed */
  private host: VectorLayerBase | undefined;

  /** The labels `symbols` shows; `ownTiles` makes the vector layer that brings them when the basemap has none free */
  constructor(
    private readonly context: VectorTilesContext,
    private readonly symbols: SymbolLayer,
    private readonly options: LabelsOptions,
    private readonly ownTiles: () => VectorLayerBase,
  ) {
    this.style = this.load();
    // Reported by the style's `ready`, or by `labelsKept`
    this.style.catch(() => undefined);
    this.host = this.vectors().find((layer) => !layer.labelled && context.map.hasLayer(layer));
    // Its tiles do not wait for the labels: its fills and lines are drawn while the sprites load (as MapLibre's tiles
    // are asked before the sprite is in)
    if (this.host) this.host.labelsComing = true;
    this.host?.whenRemoved.push(() => this.hostRemoved());

    context.layers.add(symbols);
    context.stopWith(symbols, () => this.stop());
    this.refresh();
  }

  /** Puts the labels where the basemap's buildings now ask for them, roofs or ground, their tiles chosen the first time.
   * Called when a vector layer of the basemap raises buildings, no longer does, or is removed. The map is not idle
   * meanwhile (as MapLibre's waits for the style's sprite) */
  refresh(): void {
    if (this.context.destroyed()) return;
    this.context
      .trackUntilRemoved(this.update())
      // Reported where the style or the vector layer fails
      .catch(() => undefined)
      .finally(() => this.releaseHost());
  }

  /** The style's symbol layers kept. Its icons' sprites are given to the engine before its labels */
  private async load(): Promise<LabelsStyle> {
    const { context, options } = this;
    const { style, engineStyle } = await context.ready;
    const kept = labelsKept(style.layers, options.layers ?? (() => true));

    if (!context.destroyed() && engineStyle.showsIcons()) await context.addSprites();

    return { kept, engineStyle };
  }

  /** The basemap's vector layers, but those that only bring labels */
  private vectors(): VectorLayerBase[] {
    return [...this.context.layers].filter((l): l is VectorLayerBase => l instanceof VectorLayerBase && !l.worksFor);
  }

  private async update(): Promise<void> {
    const { kept, engineStyle } = await this.style;
    const vectors = this.vectors();

    // Whether they raise buildings is known with their style
    await Promise.all(vectors.map((layer) => layer.styled));

    const { state, context, symbols } = this;
    const onRoofs = this.options.occluded ?? vectors.some((layer) => layer.raisesBuildings);

    // The labels may have been removed while the style loaded
    if (state.name === 'removed' || context.destroyed() || !context.map.hasLayer(symbols)) return;
    if (state.name === 'shown' && state.onRoofs === onRoofs) return;

    const { layer, own } = state.name === 'shown' ? state : this.chooseTiles();

    this.state = { name: 'shown', layer, own, onRoofs };
    symbols.setStyle({ occluded: onRoofs });
    layer.setLabels(engineStyle.labels(kept, onRoofs), symbols, context.iconPrefix);
  }

  /** The vector layer whose tiles bring the labels: the host, or one of their own */
  private chooseTiles(): { layer: VectorLayerBase; own: boolean } {
    if (this.host) return { layer: this.host, own: false };

    const layer = this.ownTiles();

    layer.worksFor = this.symbols;

    return { layer, own: true };
  }

  /** The host has its labels, or will not have them: other labels may take its tiles */
  private releaseHost(): void {
    if (this.host) this.host.labelsComing = false;
  }

  /** The labels stay without their host: tiles of their own bring them from now on */
  private hostRemoved(): void {
    this.releaseHost();
    this.host = undefined;
    if (this.state.name === 'removed') return;
    if (this.state.name === 'shown' && !this.state.own) this.state = { name: 'waiting' };
    this.refresh();
  }

  /** The symbol layer removed, or the whole basemap */
  private stop(): void {
    const { state, context } = this;

    this.state = { name: 'removed' };
    context.labels.delete(this);
    this.releaseHost();
    // Other labels may take its tiles from now on: an update still under way must not release them
    this.host = undefined;
    if (state.name !== 'shown') return;
    if (!state.own) state.layer.dropLabels();
    else if (context.map.hasLayer(state.layer)) state.layer.remove();
  }
}
