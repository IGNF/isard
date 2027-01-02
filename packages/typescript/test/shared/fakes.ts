/**
 * Test doubles: the WebAssembly engine module (mocked once for the whole test run, configured per test through
 * `wasm`), a minimal DOM and a manual frame scheduler. Import this file before importing (dynamically) a module that
 * loads the engine (`../src/generated/wasm/isard_webgpu.js`).
 */
import { mock } from 'bun:test';
import { readFileSync } from 'node:fs';
import type { LineOfSightResult } from '../../src/generated/types.ts';
import {
  type Camera,
  checkLayerStyle,
  checkNetwork,
  Engine,
  FeatureExpressions,
  type FirstPersonView,
  initSync,
  loadVectorStyle,
  type PickResult,
} from '../../src/generated/wasm/isard_webgpu.js';
import { fakeAtlases } from '../cartography/fake-atlases.ts';

type Call = [name: string, args: unknown[]];

/** The credits the stand-in engine gives back for a relief */
export const TERRAIN_CREDITS = 'Relief credits of the engine';

/** A stand-in for the engine: records every call; methods not defined here return a new id (`add…`) or undefined */
export class FakeEngine {
  static instances: FakeEngine[] = [];
  /** What `Engine.customMatrix` answers (the engine draws a custom layer meanwhile, else undefined) */
  static matrix: Float32Array | undefined;
  static customMatrix(_lon: number, _lat: number, _altitude: number): Float32Array | undefined {
    return FakeEngine.matrix;
  }
  /** The geoid's height, the real one: computed without a GPU */
  static readonly geoidHeight = Engine.geoidHeight;
  /** Methods that throw in the next engine created */
  static failNext = new Set<string>();
  calls: Call[] = [];
  cam: Camera = { center: [0, 0], zoom: 0, pitch: 0, bearing: 0 };
  /** What `render` returns: true while tiles load */
  loading = false;
  /** What `flying` returns: an engine's flight under way (`flyTo`, `easeTo`, `fitBounds`) */
  flight = false;
  /** Where `project` puts a position `height` metres up (CSS pixels), none by default (behind the camera) */
  projecting: ((lon: number, lat: number, height: number) => [number, number]) | undefined;
  /** Whether `requestPick` takes a request (its number), else 0 */
  canPick = true;
  /** Answers of `pollPick`, one per call (undefined: not ready yet) */
  polls: (PickResult | undefined)[] = [];
  boundsValue: [number, number, number, number] = [1, 2, 3, 4];
  /** The street-level eye (`setFirstPerson`) */
  eye: Required<FirstPersonView> | undefined;
  /** The camera `cameraMoved` last told */
  toldCamera: string | undefined;
  /** What `tiles3dFocusPending` answers: the tiles of a 3D Tiles layer's focus box still to load */
  focusPending: number | undefined = 0;
  /** What `tiles3dBounds` answers: the box of a 3D Tiles layer's root, undefined before its tileset */
  tilesetBounds: Float64Array | undefined;
  /** What `tiles3dCoverage` answers: the ground boxes of a 3D Tiles layer's tiles in a box, undefined before its
   * tilesets there are read */
  tilesetCoverage: Float64Array | undefined;
  /** What `lineOfSight` answers: the line's result, undefined until measured */
  sight: LineOfSightResult | undefined;
  /** What `elevationAt` answers */
  elevation: number | undefined;
  /** What `sceneImagePackets` answers: the JSON of the packets read from a video's metadata */
  packets: string | undefined;
  /** What `memory` answers: two numbers a layer, its id and its bytes */
  memoryValue = new Float64Array();
  freed = false;
  /** Methods that throw, to test failures */
  failing = new Set<string>();
  /** Runs while a frame is drawn (the custom layers' callbacks) */
  onRender: (() => void) | undefined;
  /** Its `GPUDevice` (`gpuDevice`): one per engine, lost by `loseDevice` or once freed (destroyed, as wgpu drops it) */
  private resolveLost: (info: { reason: string; message: string }) => void = () => undefined;
  readonly device = {
    lost: new Promise<{ reason: string; message: string }>((resolve) => {
      this.resolveLost = resolve;
    }),
    // What the probe of a video's copy uses (`map/in-scene.ts`): a device taking videos
    createTexture: () => ({ destroy: () => undefined }),
    queue: { copyExternalImageToTexture: () => undefined },
  };
  private nextId = 1;
  private nextPick = 0;
  /** The ids of its layers in drawing order, bottom first: a layer added goes on top, the page gives the order after
   * (`setLayerOrder`) */
  readonly order: number[] = [];

  constructor(
    readonly canvas: unknown,
    readonly onRequest: () => void,
    /** The canvas multisampled (`GeoMapOptions.antialias`), undefined for the engine's default */
    readonly antialias?: boolean,
  ) {
    FakeEngine.instances.push(this);
    FakeEngine.failNext.forEach((name) => {
      this.failing.add(name);
    });
    FakeEngine.failNext.clear();

    // The engine refuses a style whose color is none (`FeatureStyle::parse`), but for one a function gave a feature
    // alone: drawn in the default, with a warning
    const readStyle = (style: string) => {
      if (Object.values(JSON.parse(style)).includes('nocolor'))
        throw new Error('isard: color: "nocolor" is not a CSS color');
    };
    const own: Record<string, (...args: never[]) => unknown> = {
      styleFeatures: (_id: number, _kind: string, style: string) => readStyle(style),
      checkFeatureStyle: (_kind: string, style: string) => readStyle(style),
      gpuDevice: () => this.device,
      // The engine reads it and refuses a color that is not a text (`Atmosphere::from_json`)
      setAtmosphere: (atmosphere?: { skyColor?: unknown }) => {
        if (atmosphere?.skyColor !== undefined && typeof atmosphere.skyColor !== 'string')
          throw new Error('isard: atmosphere: invalid type');
      },
      // The engine refuses a line without both its ends
      setSightLines: (lines: { from?: unknown; to?: unknown }[]) => {
        if (lines.some((line) => !line.from || !line.to)) throw new Error('isard: line of sight: from and to');
      },
      // The credits of the relief the engine read (`TERRAIN_CREDITS`), none without one
      setTerrain: (options?: string) => (options === undefined ? [] : [TERRAIN_CREDITS]),
      camera: () => ({ ...this.cam, center: [...this.cam.center] }),
      // What the camera leaves out (or gives undefined) kept; as the engine's camera clamp: longitude and bearing
      // wrapped to [-180, 180)
      setCamera: (camera: Partial<Camera>) => {
        const wrap = (degrees: number) =>
          degrees >= -180 && degrees < 180 ? degrees : ((((degrees + 540) % 360) + 360) % 360) - 180;
        const given = Object.fromEntries(Object.entries(camera).filter(([, value]) => value !== undefined));
        const {
          center: [lon, lat],
          zoom,
          pitch,
          bearing,
        } = { ...this.cam, ...given };

        this.cam = { center: [wrap(lon), lat], zoom, pitch, bearing: wrap(bearing) };
        this.eye = undefined;
      },
      // Moved since the last call, as the engine's key of the camera: true the first time
      cameraMoved: () => {
        const key = JSON.stringify(this.cam);
        const moved = key !== this.toldCamera;

        this.toldCamera = key;

        return moved;
      },
      getFirstPerson: () => this.eye,
      setFirstPerson: (view: FirstPersonView | undefined) => {
        this.eye = view && { height: 1.7, pitch: 90, fov: 75, ...view };
      },
      bounds: () => this.boundsValue,
      tiles3dFocusPending: () => this.focusPending,
      tiles3dBounds: () => this.tilesetBounds,
      sceneImagePackets: () => this.packets,
      tiles3dCoverage: () => this.tilesetCoverage,
      lineOfSight: () => this.sight,
      elevationAt: () => this.elevation,
      // Every point outside: a zero count, then no feature
      volumesAt: () => new Uint32Array(1),
      memory: () => this.memoryValue,
      // A device without `timestamp-query`: no GPU timing
      setGpuTiming: () => false,
      gpuTimings: () => new Float64Array(),
      flying: () => this.flight,
      render: () => {
        this.onRender?.();

        return this.loading;
      },
      requestPick: () => {
        this.nextPick += 1;

        return this.canPick ? this.nextPick : 0;
      },
      pollPick: () => this.polls.shift(),
      ground: (x: number, y: number) => [x / 10, y / 10],
      project: (lon: number, lat: number, height: number) => this.projecting?.(lon, lat, height),
      textureFormats: () => ({ astc: false, bptc: false, etc: false, s3tc: false }),
      setLayerOrder: (ids: Uint32Array) => {
        this.order.splice(0, this.order.length, ...ids, ...this.order.filter((id) => !ids.includes(id)));
      },
      removeLayer: (id: number) => {
        const at = this.order.indexOf(id);

        if (at >= 0) this.order.splice(at, 1);
      },
      ...fakeAtlases(),
      takeAtlases: () => ({ atlases: true }),
      free: () => {
        this.freed = true;
        this.loseDevice('destroyed');
      },
    };

    // biome-ignore lint/correctness/noConstructorReturn: a recording proxy stands for the engine
    return new Proxy(this, {
      get: (target, name, receiver) => {
        // Not a promise: an engine made asynchronously is awaited
        if (typeof name === 'symbol' || name === 'then' || name in target) return Reflect.get(target, name, receiver);

        return (...args: unknown[]) => {
          target.calls.push([name, args]);
          if (target.failing.has(name)) throw new Error(`engine: ${name} failed`);
          // As wasm-bindgen's: a freed engine's methods throw
          if (target.freed && name !== 'free') throw new Error('null pointer passed to rust');

          const f = own[name];

          if (f) return (f as (...a: unknown[]) => unknown)(...args);

          if (!name.startsWith('add')) return undefined;

          const id = target.nextId++;

          target.order.push(id);

          return id;
        };
      },
    });
  }

  /** Its device lost (`reason`: 'unknown' as a driver reset, 'destroyed' as a device dropped) */
  loseDevice(reason = 'unknown'): void {
    this.resolveLost({ reason, message: '' });
  }

  /** The arguments of each call to `name` */
  args(name: string): unknown[][] {
    return this.calls.filter(([n]) => n === name).map(([, a]) => a);
  }

  /** The arguments of the last call to `name` */
  last(name: string): unknown[] | undefined {
    return this.args(name).at(-1);
  }
}

/** The engine on wgpu (`isard_webgpu.js`): the same, made asynchronously */
export class GpuFakeEngine extends FakeEngine {
  /** The next creations that fail (WebGPU giving no device) */
  static refusals = 0;
  /** Awaited before an engine is made: a test holds the next engine back (the GPU lost, not given back yet) */
  static gate: Promise<void> | undefined;
  static create = async (canvas: unknown, onRequest: () => void, antialias?: boolean): Promise<GpuFakeEngine> => {
    await GpuFakeEngine.gate;
    if (GpuFakeEngine.refusals > 0) {
      GpuFakeEngine.refusals -= 1;
      throw new Error('no adapter');
    }

    return new GpuFakeEngine(canvas, onRequest, antialias);
  };
}

/** The engines' init, configurable per test */
export const wasm = {
  init: mock(async (_input?: unknown) => ({})),
};

/** A task's output as the 3D Tiles module gives it (`TaskOutput`): `word`, the images given, what is transferred */
export const taskOutput = (word: bigint, images: object[] = []) => {
  const words = BigUint64Array.of(word);
  const transfer = images.flatMap((image): unknown[] =>
    'levels' in image
      ? (image as { levels: { data: Uint8Array }[] }).levels.map((level) => level.data.buffer)
      : [image],
  );

  return { words, images, transfer: [words.buffer, ...transfer] };
};

/** A bitmap as a fake `createImageBitmap` gives it */
export const bitmap = () => ({ close: () => undefined });

/** What a task of the 3D Tiles module (or of one built with a decoder) gives: its output, or its file handed over */
type ModuleOutput = Promise<
  | ReturnType<typeof taskOutput>
  | { module: 'sog'; content: Uint8Array; requests?: undefined }
  | { module: 'ktx2' | 'draco'; content: Uint8Array; requests: unknown[] }
>;
/** A content's task: its input, its signal, the GPU's formats, the file handed over, its Draco geometry */
type ModuleTask = (
  input: Uint8Array,
  signal: AbortSignal,
  formats: unknown,
  content?: Uint8Array,
  draco?: unknown[],
) => ModuleOutput;
/** A model's task: its input, the GPU's formats, the file the worker downloaded, its Draco geometry */
type ModelTask = (input: Uint8Array, formats: unknown, content: Uint8Array, draco?: unknown[]) => ModuleOutput;

/** The 3D Tiles module of the workers (`isard_tiles3d.js`), configurable per test */
export const tiles3dWasm = {
  init: mock(async (_input?: unknown) => ({})),
  runTiles3dTask: mock<ModuleTask>(async () => taskOutput(1n)),
  runModelTask: mock<ModelTask>(async () => taskOutput(5n)),
  setRequestHeaders: mock((_prefixes: string[], _counts: Uint32Array, _pairs: string[]) => undefined),
  setUrlCheck: mock((_check?: ((url: string) => boolean) | null) => undefined),
};

/** The engine's reader of a style's raster layers (`isard_layers::maplibre_style::rasters`, tested there): each opaque
 * before its `maxzoom` */
export class FakeStyleRasters {
  /** The operators `unsupported` answers */
  static unsupportedOperators: string[] = [];
  private readonly rasters: { type: string; source: string; maxzoom?: number }[];

  constructor(layers: string, sources: string[]) {
    const given: FakeStyleRasters['rasters'] = JSON.parse(layers);

    this.rasters = given.filter((layer) => layer.type === 'raster' && sources.includes(layer.source));
  }

  sources(): string[] {
    return this.rasters.map((layer) => layer.source);
  }

  unsupported(): string[] {
    return FakeStyleRasters.unsupportedOperators;
  }

  under(): number {
    return 0;
  }

  opacities(zoom: number): Float64Array {
    return Float64Array.from(this.rasters, ({ maxzoom = 24 }) => (zoom < maxzoom ? 1 : 0));
  }

  free(): void {}
}

/** What the engine's module computes without a GPU, the real one: a style loaded, its expressions, the colors of a
 * ramp */
const computed = { checkLayerStyle, checkNetwork, FeatureExpressions, loadVectorStyle };

initSync({ module: readFileSync(new URL('../../src/generated/wasm/isard_webgpu_bg.wasm', import.meta.url)) });

const bindings = (Engine: typeof FakeEngine) => () => ({
  ...computed,
  default: (input?: unknown) => wasm.init(input),
  Engine,
  StyleRasters: FakeStyleRasters,
});
mock.module('../../src/generated/wasm/isard_tiles3d.js', () => ({
  default: (input?: unknown) => tiles3dWasm.init(input),
  runTiles3dTask: (...args: Parameters<ModuleTask>) => tiles3dWasm.runTiles3dTask(...args),
  runModelTask: (...args: Parameters<ModelTask>) => tiles3dWasm.runModelTask(...args),
  setRequestHeaders: (...args: Parameters<typeof tiles3dWasm.setRequestHeaders>) =>
    tiles3dWasm.setRequestHeaders(...args),
  setUrlCheck: (check?: ((url: string) => boolean) | null) => tiles3dWasm.setUrlCheck(check),
}));

mock.module('../../src/generated/wasm/isard_webgpu.js', bindings(GpuFakeEngine));

/** The Draco module (`isard_draco.js`, the decoder alone): a request's geometry, one point */
export const dracoWasm = {
  init: mock(async (_input?: unknown) => ({})),
  decodeDraco: mock((_request: unknown) => ({ mesh: 0, primitive: 0, positions: new Float32Array(3) })),
};
mock.module('../../src/generated/wasm/isard_draco.js', () => ({
  default: (input?: unknown) => dracoWasm.init(input),
  decodeDraco: (request: unknown) => dracoWasm.decodeDraco(request),
}));
/** The 3D Tiles module built with a decoder (`isard_ktx2.js`, `isard_sog.js`), configurable per test: what it gives
 * for a file handed over */
const withDecoder = (output: () => ReturnType<typeof taskOutput>) => ({
  init: mock(async (_input?: unknown) => ({})),
  runTiles3dTask: mock<ModuleTask>(async () => output()),
  runModelTask: mock<ModelTask>(async () => output()),
});
export const ktx2Wasm = withDecoder(() =>
  taskOutput(1n, [{ format: 0x83f0, levels: [{ width: 4, height: 4, data: new Uint8Array(8) }] }]),
);
export const sogWasm = withDecoder(() => taskOutput(4n));
const decoderModule = (fake: ReturnType<typeof withDecoder>) => () => ({
  default: (input?: unknown) => fake.init(input),
  runTiles3dTask: (...args: Parameters<ModuleTask>) => fake.runTiles3dTask(...args),
  runModelTask: (...args: Parameters<ModelTask>) => fake.runModelTask(...args),
});
mock.module('../../src/generated/wasm/isard_ktx2.js', decoderModule(ktx2Wasm));
mock.module('../../src/generated/wasm/isard_sog.js', decoderModule(sogWasm));
/** The COLLADA module of the workers, configurable per test: a document decoded into two words, without images */
export const colladaWasm = {
  init: mock(async (_input?: unknown) => ({})),
  runColladaTask: mock(
    async (_url: string, _content: Uint8Array, _images: Record<string, string>, _signal: AbortSignal) => {
      const words = new BigUint64Array(2);

      return { words, images: [] as (ImageBitmap | null)[], transfer: [words.buffer] as Transferable[] };
    },
  ),
};
mock.module('../../src/generated/wasm/isard_collada.js', () => ({
  default: (input?: unknown) => colladaWasm.init(input),
  runColladaTask: (url: string, content: Uint8Array, images: Record<string, string>, signal: AbortSignal) =>
    colladaWasm.runColladaTask(url, content, images, signal),
  setRequestHeaders: () => undefined,
  setUrlCheck: () => undefined,
}));

/** The IFC module of the workers, configurable per test: a file of `storeys` (the IFC numbers of each one's
 * elements), each storey meshed into two words, its elements' properties named after them */
export const ifcWasm = {
  init: mock(async (_input?: unknown) => ({})),
  storeys: [[5], [6]],
  free: mock(() => {}),
  meshStorey: mock(
    (
      _ids: Uint32Array,
      _colors: Float32Array,
      _vertexCounts: Uint32Array,
      _positions: Float32Array,
      _indexCounts: Uint32Array,
      _indices: Uint32Array,
      _shift: Float64Array,
    ) => new BigUint64Array(2),
  ),
  summary: mock(() => '{"storeys":[],"elements":[]}'),
};

/** `IfcFile` of the IFC module, as `ifcWasm` configures it */
class FakeIfcFile {
  get storeyCount(): number {
    return ifcWasm.storeys.length;
  }

  storeyElements(storey: number): Uint32Array {
    return Uint32Array.from(ifcWasm.storeys[storey] ?? []);
  }

  meshStorey(...call: Parameters<typeof ifcWasm.meshStorey>): BigUint64Array {
    return ifcWasm.meshStorey(...call);
  }

  summary(): string {
    return ifcWasm.summary();
  }

  properties(element: number): string {
    return `{"Attributes":{"Name":"element ${element}"}}`;
  }

  free(): void {
    ifcWasm.free();
  }
}
mock.module('../../src/generated/wasm/isard_ifc.js', () => ({
  default: (input?: unknown) => ifcWasm.init(input),
  IfcFile: FakeIfcFile,
}));

/** A point cloud module's fakes: its task's words (`Loaded::Throttled`), whether a task needs Brotli (its first byte
 * 9 here), the request rules it was given */
const pointCloudModule = () => ({
  init: mock(async (_input?: unknown) => ({})),
  runPointCloudTask: mock(async (_input: Uint8Array, _signal: AbortSignal) => BigUint64Array.of(5n)),
  pointCloudTaskNeedsBrotli: mock((input: Uint8Array) => input[0] === 9),
  setRequestHeaders: mock((_prefixes: string[], _counts: Uint32Array, _pairs: string[]) => undefined),
  setUrlCheck: mock((_check?: ((url: string) => boolean) | null) => undefined),
});
/** The point cloud module of the workers, configurable per test */
export const pointsWasm = pointCloudModule();
/** The Potree module of the workers (BROTLI nodes) */
export const potreeWasm = pointCloudModule();
/** A module's fakes as the module's exports */
const moduleOf = (fakes: typeof pointsWasm) => ({
  default: (input?: unknown) => fakes.init(input),
  runPointCloudTask: (...args: Parameters<typeof fakes.runPointCloudTask>) => fakes.runPointCloudTask(...args),
  pointCloudTaskNeedsBrotli: (input: Uint8Array) => fakes.pointCloudTaskNeedsBrotli(input),
  setRequestHeaders: (...args: Parameters<typeof fakes.setRequestHeaders>) => fakes.setRequestHeaders(...args),
  setUrlCheck: (check?: ((url: string) => boolean) | null) => fakes.setUrlCheck(check),
});
mock.module('../../src/generated/wasm/isard_potree.js', () => moduleOf(potreeWasm));

// The tasks a page without workers loads by URL (`decoder.page.js`, a file the build makes beside the module):
// here, their source
Bun.plugin({
  name: 'decoder.page.js',
  setup: (build) => {
    build.onResolve({ filter: /\/decoder\.page\.js$/ }, () => ({
      path: new URL('../../src/workers/decoder.page.ts', import.meta.url).pathname,
    }));
  },
});
mock.module('../../src/generated/wasm/isard_points.js', () => moduleOf(pointsWasm));

// ── DOM ──

type Handler = (event: { type: string } & Record<string, unknown>) => void;

export class FakeElement {
  readonly style: Record<string, string> = {};
  readonly dataset: Record<string, string> = {};
  readonly attributes = new Map<string, string>();
  readonly listeners = new Map<string, Set<Handler>>();
  children: FakeElement[] = [];
  parent: FakeElement | undefined;
  className = '';
  textContent = '';
  innerHTML = '';
  tabIndex = -1;
  clientWidth = 800;
  clientHeight = 600;
  width = 0;
  height = 0;
  readonly classList = {
    add: (...names: string[]) => this.setClasses([...this.classes(), ...names]),
    remove: (...names: string[]) => this.setClasses(this.classes().filter((c) => !names.includes(c))),
    contains: (name: string) => this.classes().includes(name),
    toggle: (name: string, force?: boolean) => {
      const on = force ?? !this.classList.contains(name);

      if (on) this.classList.add(name);
      else this.classList.remove(name);

      return on;
    },
  };

  /** 3 for a text, 1 for an element */
  readonly nodeType: number;

  constructor(readonly tagName: string) {
    this.nodeType = tagName === '#text' ? 3 : 1;
  }

  private classes(): string[] {
    return this.className.split(/\s+/).filter(Boolean);
  }

  private setClasses(names: string[]): void {
    this.className = [...new Set(names)].join(' ');
  }

  append(...children: FakeElement[]): void {
    children.forEach((child) => {
      child.remove();
      child.parent = this;
      this.children.push(child);
    });
  }

  prepend(...children: FakeElement[]): void {
    children.reverse().forEach((child) => {
      child.remove();
      child.parent = this;
      this.children.unshift(child);
    });
  }

  replaceChildren(...children: FakeElement[]): void {
    [...this.children].forEach((child) => {
      child.remove();
    });
    this.append(...children);
  }

  remove(): void {
    if (!this.parent) return;
    this.parent.children = this.parent.children.filter((c) => c !== this);
    this.parent = undefined;
  }

  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }

  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }

  hasAttribute(name: string): boolean {
    return this.attributes.has(name);
  }

  addEventListener(type: string, handler: Handler): void {
    const set = this.listeners.get(type) ?? new Set();

    this.listeners.set(type, set);
    set.add(handler);
  }

  removeEventListener(type: string, handler: Handler): void {
    this.listeners.get(type)?.delete(handler);
  }

  dispatch(type: string, fields: Record<string, unknown> = {}): void {
    [...(this.listeners.get(type) ?? [])].forEach((handler) => {
      handler({ type, preventDefault() {}, ...fields });
    });
  }

  querySelectorAll(): FakeElement[] {
    return [];
  }

  get localName(): string {
    return this.tagName;
  }

  get childNodes(): FakeElement[] {
    return this.children;
  }

  /** No 2D context: what draws into one is left out */
  getContext(): null {
    return null;
  }

  /** Reads of the element's place on the page (a forced layout in a browser) */
  rectReads = 0;
  left = 0;
  top = 0;

  getBoundingClientRect(): { left: number; top: number; width: number; height: number } {
    this.rectReads += 1;

    return { left: this.left, top: this.top, width: this.clientWidth, height: this.clientHeight };
  }

  setPointerCapture(): void {}

  hasPointerCapture(): boolean {
    return false;
  }

  releasePointerCapture(): void {}

  appendChild(child: FakeElement): FakeElement {
    this.append(child);

    return child;
  }

  get ownerDocument(): FakeDocument {
    return fakeDocument;
  }
}

/** A `<template>`: the HTML given to it parsed (by Bun's own parser) into the nodes of its `content` */
class FakeTemplate {
  readonly content = new FakeElement('#fragment');

  set innerHTML(html: string) {
    const open = [this.content];

    new HTMLRewriter()
      .on('*', {
        element(element) {
          const made = new FakeElement(element.tagName);

          for (const [name, value] of element.attributes) made.setAttribute(name, value);
          open.at(-1)?.append(made);
          if (!element.canHaveContent) return;
          open.push(made);
          element.onEndTag(() => {
            open.pop();
          });
        },
      })
      .onDocument({
        text({ text }) {
          if (text) open.at(-1)?.append(fakeDocument.createTextNode(text));
        },
      })
      .transform(html);
  }
}

/** The text an element shows, that of its children included */
export const textOf = (element: FakeElement): string => element.textContent + element.children.map(textOf).join('');

/** The text of the credits a map shows, undefined without their control */
export const creditsOf = (element: FakeElement): string | undefined =>
  element.className === 'isard-attrib-inner' ? textOf(element) : element.children.map(creditsOf).find(Boolean);

class FakeDocument {
  head = new FakeElement('head');
  createElement(tag: string): FakeElement {
    return tag === 'template' ? (new FakeTemplate() as unknown as FakeElement) : new FakeElement(tag);
  }

  /** A text as an element of its own, its content the text */
  createTextNode(text: string): FakeElement {
    const node = new FakeElement('#text');

    node.textContent = text;

    return node;
  }

  createElementNS(_namespace: string, tag: string): FakeElement {
    return new FakeElement(tag);
  }
}

const fakeDocument = new FakeDocument();

// ── Frames ──

/** requestAnimationFrame by hand: `frames.run(now)` calls the callbacks queued so far */
export class Frames {
  private queue = new Map<number, (now: number) => void>();
  private next = 1;
  readonly request = (callback: (now: number) => void): number => {
    const id = this.next++;

    this.queue.set(id, callback);

    return id;
  };
  readonly cancel = (id: number): void => {
    this.queue.delete(id);
  };
  get pending(): number {
    return this.queue.size;
  }
  /** Runs the callbacks queued before this call (those they queue wait for the next run) */
  run(now = performance.now()): void {
    const callbacks = [...this.queue.values()];

    this.queue.clear();
    callbacks.forEach((callback) => {
      callback(now);
    });
  }
  /** Runs frames until none is asked for (at most `max`) */
  flush(max = 50, now = performance.now()): void {
    for (let i = 0; i < max && this.queue.size > 0; i += 1) this.run(now);
  }
}

/** Replaces globals for the time of a test file; returns the function that puts them back */
export const setGlobals = (values: Record<string, unknown>): (() => void) => {
  const g = globalThis as Record<string, unknown>;
  const saved = Object.keys(values).map((key) => [key, Object.getOwnPropertyDescriptor(g, key)] as const);

  Object.entries(values).forEach(([key, value]) => {
    Object.defineProperty(g, key, { value, configurable: true, writable: true });
  });

  return () => {
    saved.forEach(([key, descriptor]) => {
      if (descriptor) Object.defineProperty(g, key, descriptor);
      else delete g[key];
    });
  };
};

/** Records what ResizeObserver watches */
export class FakeResizeObserver {
  static instances: FakeResizeObserver[] = [];
  observed: unknown[] = [];
  disconnected = false;
  constructor(readonly callback: () => void) {
    FakeResizeObserver.instances.push(this);
  }
  observe(target: unknown): void {
    this.observed.push(target);
  }
  disconnect(): void {
    this.disconnected = true;
  }
}

/** The globals a map needs, with a frame scheduler */
export const domGlobals = (frames: Frames): Record<string, unknown> => {
  return {
    document: fakeDocument,
    window: { devicePixelRatio: 2 },
    getComputedStyle: () => ({ position: 'static' }),
    ResizeObserver: FakeResizeObserver,
    requestAnimationFrame: frames.request,
    cancelAnimationFrame: frames.cancel,
  };
};

/** The smallest valid WebAssembly module (magic number, version 1) */
export const EMPTY_WASM = Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);
