/**
 * A map's description as it was given (`GeoMap.create`, `map.add`, `map.load`, `map.setSpec`), what `map.toSpec`
 * gives back, and the map brought from it to another description: the scene's settings changed, the camera moved, the
 * controls replaced where they changed, each layer kept, restyled, given its new data, or made anew, the layers gone
 * removed, the new ones added, all in the description's order.
 */

import { applyLayerChange, type BoundLayerSpec, layerChange } from '../bind/layers.ts';
import { IGN_PRESETS } from '../cartography/geoplateforme.ts';
import { VectorTiles } from '../cartography/vectortiles.ts';
import { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { defaultBackground } from '../settings.ts';
import type { MapDescription } from '../types.api.ts';
import type { GeoMapOptions } from '../types.ts';
import { type ControlSpec, controlOf } from '../ui/control-spec.ts';
import type { Control } from '../ui/controls.ts';
import { sameJson } from '../util/same.ts';
import { type DescribedLayer, type Downloads, downloaded, type Loaded, loadSpec } from './layer-spec.ts';

/** The camera's settings of a description */
const CAMERA = ['center', 'zoom', 'pitch', 'bearing'] as const;

/** The scene's settings: the description's other keys */
type Scene = Omit<MapDescription, 'layers' | 'controls' | (typeof CAMERA)[number]>;

/** A described layer on the map, what it was added as, and how a description finds it again */
interface Entry {
  key: string;
  spec: DescribedLayer;
  loaded: Loaded;
}

/** The layers read from a file or a server: made anew whatever changed */
const LOADED_TYPES: ReadonlySet<string> = new Set(['pmtiles', 'mbtiles', 'geopackage', 'nitf', 'photo']);

/** How a description finds a layer again: its `id`, else its place among those of its type */
const keysOf = (specs: readonly DescribedLayer[]): string[] => {
  const counts = new Map<string, number>();

  return specs.map((spec) => {
    if (spec.id !== undefined) return `id:${spec.id}`;

    const n = counts.get(spec.type) ?? 0;

    counts.set(spec.type, n + 1);

    return `${spec.type}:${n}`;
  });
};

/** A description with its preset's settings under its own */
const expanded = <T extends Pick<GeoMapOptions, 'preset'>>(spec: T): T =>
  spec.preset ? { ...IGN_PRESETS[spec.preset], ...spec } : spec;

/** The layers a loaded description gives */
const layersOf = (loaded: Loaded): Layer[] => {
  if (Array.isArray(loaded)) return loaded;

  return loaded instanceof Layer ? [loaded] : [];
};

/** Whether what a description gave is still on the map */
const stillThere = (map: GeoMap, loaded: Loaded): boolean =>
  loaded instanceof VectorTiles || layersOf(loaded).some((layer) => map.hasLayer(layer));

/** Takes what a description gave off the map */
const removeLoaded = (loaded: Loaded): void => {
  if (loaded instanceof VectorTiles) loaded.remove();
  layersOf(loaded)
    .filter((layer) => !layer.removed)
    .forEach((layer) => {
      layer.remove();
    });
};

/** A scene's setting changed: its setter called with the new value, or the default it was made with */
const applyScene = (map: GeoMap, prev: Scene, next: Scene): void => {
  const changed = (key: keyof Scene) => !sameJson(prev[key], next[key]);

  const earth = (next.body ?? 'earth') === 'earth';

  if (changed('body')) throw new Error('isard: a map keeps its body (the Earth, the Moon…): make another map');
  if (changed('basemap') || changed('hillshade')) {
    map.setBasemap(next.basemap ?? (earth ? 'osm-positron' : 'none'), next.hillshade ?? 0);
  }
  if (changed('projection')) map.setProjection(next.projection ?? 'globe');
  if (changed('terrain')) map.setTerrain(next.terrain ?? false);
  if (changed('atmosphere')) map.setAtmosphere(next.atmosphere);
  if (changed('sky')) map.setSky(next.sky ?? true);
  if (changed('background')) map.setBackground(next.background ?? defaultBackground(earth));
  if (changed('sun')) map.setSun(next.sun);
  if (changed('quality') && next.quality !== undefined) map.setQuality(next.quality);
  if (changed('loading')) map.setLoading(next.loading ?? 'immediate');
  if (changed('targetFrameRate')) map.setTargetFrameRate(next.targetFrameRate);
  if (changed('minZoom')) map.setMinZoom(next.minZoom ?? 0);
  if (changed('maxZoom')) map.setMaxZoom(next.maxZoom ?? 22);
  if (changed('maxPitch')) map.setMaxPitch(next.maxPitch ?? 70);
  if (changed('collisions')) map.setCollisions(next.collisions ?? { ground: true, buildings: false, clearance: 2 });
  if (changed('orthographic')) map.setOrthographic(next.orthographic ?? false);
};

/** The scene's settings of a description */
const sceneOf = (spec: MapDescription): Scene => {
  const { layers, controls, center, zoom, pitch, bearing, ...scene } = spec;

  return scene;
};

export class DescriptionState {
  private scene: Scene = {};
  private entries: Entry[] = [];
  private controls: { spec: ControlSpec; control: Control }[] = [];
  /** The credits the map placed by itself (`attributionControl`): left to a described one */
  private defaultCredits: Control | undefined;

  constructor(private readonly map: GeoMap) {}

  /** The options the map was made with, its credits placed by itself, its described controls */
  started(options: GeoMapOptions, credits: Control | undefined, controls: { spec: ControlSpec; control: Control }[]) {
    this.scene = sceneOf(expanded(options));
    this.defaultCredits = credits;
    this.controls = controls;
  }

  /** A layer added from its description, last */
  added(spec: DescribedLayer, loaded: Loaded): void {
    const keys = keysOf([...this.entries.map((e) => e.spec), spec]);

    this.entries.push({ key: keys.at(-1) ?? '', spec, loaded });
  }

  /** The description as given, the camera as it stands (to the centimetre, the thousandth of a level, of a degree),
   * the layers still on the map */
  toSpec(): MapDescription {
    const camera = this.map.getCamera();
    const round = (value: number, digits: number) => Number(value.toFixed(digits));
    const center: [number, number] = [round(camera.center[0], 7), round(camera.center[1], 7)];
    const zoom = round(camera.zoom, 3);
    const pitch = round(camera.pitch, 3);
    const bearing = round(camera.bearing, 3);

    this.entries = this.entries.filter((e) => stillThere(this.map, e.loaded));

    return {
      ...this.scene,
      center,
      zoom,
      pitch,
      bearing,
      layers: this.entries.map((e) => e.spec),
      controls: this.controls.map((c) => c.spec),
    };
  }

  /** The map brought to another description, only what changed applied; resolves once its layers are there */
  async setSpec(given: MapDescription): Promise<void> {
    const next = expanded(given);
    const scene = sceneOf(next);

    applyScene(this.map, this.scene, scene);
    this.scene = scene;
    this.moveCamera(next);
    this.setControls(next.controls ?? []);
    await this.setLayers(next.layers ?? []);
  }

  private moveCamera(next: MapDescription): void {
    const now = this.map.getCamera();
    const moved = Object.fromEntries(
      CAMERA.filter((key) => next[key] !== undefined && !sameJson(next[key], now[key])).map((key) => [key, next[key]]),
    );

    if (Object.keys(moved).length > 0) this.map.setCamera(moved);
  }

  /** The controls replaced when their description changed */
  private setControls(specs: readonly ControlSpec[]): void {
    if (
      sameJson(
        this.controls.map((c) => c.spec),
        specs,
      )
    ) {
      return;
    }
    this.controls.forEach(({ control }) => {
      this.map.removeControl(control);
    });
    // A described credits' control takes the place of the map's own
    if (this.defaultCredits && specs.some((spec) => spec.type === 'attribution')) {
      this.map.removeControl(this.defaultCredits);
      this.defaultCredits = undefined;
    }
    this.controls = specs.map((spec) => {
      const { control, position } = controlOf(spec);

      this.map.addControl(control, position);

      return { spec, control };
    });
  }

  /** Each layer kept, changed or made anew, the others removed, the new added; then all in the description's order */
  private async setLayers(specs: readonly DescribedLayer[]): Promise<void> {
    const keys = keysOf(specs);
    const known = new Map(this.entries.filter((e) => stillThere(this.map, e.loaded)).map((e) => [e.key, e]));
    // A file read by several layers downloaded once
    const downloads: Downloads = new Map();
    const entries = await Promise.all(
      specs.map(async (spec, i): Promise<Entry> => {
        const key = keys[i] ?? '';
        const old = known.get(key);

        known.delete(key);

        return { key, spec, loaded: await this.layer(old, spec, downloads) };
      }),
    );

    known.forEach((e) => {
      removeLoaded(e.loaded);
    });
    this.entries = entries;
    // From the top down, each under the one above it, the engine given the order once
    this.map.reorderLayers(() => {
      entries
        .flatMap((e) => layersOf(e.loaded))
        .reduceRight<Layer | undefined>((above, layer) => {
          if (above) layer.moveBefore(above);

          return layer;
        }, undefined);
    });
  }

  /** A layer brought to its new description: kept, changed, or made anew */
  private async layer(old: Entry | undefined, spec: DescribedLayer, downloads: Downloads): Promise<Loaded> {
    if (!old) return loadSpec(this.map, spec, downloads);
    if (sameJson(old.spec, spec)) return old.loaded;

    const layer = old.loaded;

    if (LOADED_TYPES.has(spec.type) || !(layer instanceof Layer)) {
      removeLoaded(layer);

      return loadSpec(this.map, spec, downloads);
    }

    // The descriptions as isard/bind compares them: a data URL is a value like another, downloaded when it changed
    const change = layerChange(old.spec as BoundLayerSpec, spec as BoundLayerSpec, sameJson);

    if (!change) return layer;
    if (change.rebuild) {
      layer.remove();

      return loadSpec(this.map, spec, downloads);
    }
    if (typeof change.own.data === 'string') change.own.data = await downloaded(change.own.data, downloads);
    applyLayerChange(layer, spec as BoundLayerSpec, change);

    return layer;
  }
}
