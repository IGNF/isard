/**
 * `<isard-map>`: the map as a custom element, for the pages and frameworks without a binding of their own (plain HTML,
 * Angular, Vue, Svelte). Registered by `defineIsardMap()`; the map created once the element is in the page, destroyed
 * once it leaves it (not when it only moves). Its simple options are attributes (`center="2.35,48.85"`, `zoom`,
 * `basemap`, `terrain`…), the others `options` set before; the map itself is `map` (`ready` resolves with it) for the
 * whole API; its events are DOM events, `isard-<event>` (`isard-load`, `isard-moveend`, `isard-click`…).
 */

import { isLiveOption, LIVE_OPTIONS } from './map/live-options.ts';
import { GeoMap } from './map.ts';
import type { GeoMapOptions, LonLat, MapEvents } from './types.ts';
import { addStyle } from './ui/style.ts';
import type { Camera } from './wasm/isard_webgpu.js';

/** The element's attributes and the options they give, read as numbers, a position, a flag or text */
const ATTRIBUTES = {
  center: 'center',
  zoom: 'zoom',
  pitch: 'pitch',
  bearing: 'bearing',
  // <api:settings> made by `bun run api` from the Rust declarations: not to edit
  'min-zoom': 'minZoom',
  'max-zoom': 'maxZoom',
  'max-pitch': 'maxPitch',
  background: 'background',
  // </api:settings>
  basemap: 'basemap',
  hillshade: 'hillshade',
  terrain: 'terrain',
  projection: 'projection',
  quality: 'quality',
  'target-frame-rate': 'targetFrameRate',
  preset: 'preset',
} as const satisfies Record<string, keyof GeoMapOptions>;

type Attribute = keyof typeof ATTRIBUTES;

const NUMBERS: readonly Attribute[] = [
  'zoom',
  'pitch',
  'bearing',
  // <api:settings-numbers> made by `bun run api` from the Rust declarations: not to edit
  'min-zoom',
  'max-zoom',
  'max-pitch',
  // </api:settings-numbers>
  'hillshade',
  'target-frame-rate',
];
const CAMERA: readonly Attribute[] = ['center', 'zoom', 'pitch', 'bearing'];

const isAttribute = (name: string): name is Attribute => name in ATTRIBUTES;

/** An attribute's value as its option takes it; undefined when absent or not readable */
const attributeValue = (name: Attribute, text: string | null): unknown => {
  if (text === null) return undefined;
  if (NUMBERS.includes(name)) {
    const n = Number(text);

    return text.trim() !== '' && Number.isFinite(n) ? n : undefined;
  }
  if (name === 'center') {
    const [lon, lat] = text.split(',').map(Number);

    return lon !== undefined && lat !== undefined && Number.isFinite(lon) && Number.isFinite(lat)
      ? ([lon, lat] satisfies LonLat)
      : undefined;
  }
  // The relief: on (present, empty or "true"), off ("false"), or a model by name ("ign")
  if (name === 'terrain') {
    if (text === '' || text === 'true') return true;

    return text === 'false' ? false : text;
  }

  return text;
};

/** The map's events the element tells, each as `isard-<name>` */
const EVENTS = [
  'movestart',
  'move',
  'moveend',
  'resize',
  'hover',
  'hoverfeature',
  'click',
  'render',
  'quality',
  'gpulost',
  'idle',
  'leave',
  'clipvolume',
] as const satisfies readonly (keyof MapEvents)[];

type ElementEvent = (typeof EVENTS)[number];

const isMapEvent = (name: string): name is ElementEvent => EVENTS.some((event) => event === name);

/** The element's DOM events and their `detail` */
export type IsardMapEventMap = { [K in ElementEvent as `isard-${K}`]: CustomEvent<MapEvents[K]> } & {
  'isard-load': CustomEvent<GeoMap>;
  'isard-error': CustomEvent<unknown>;
};

/** A custom element extends HTMLElement, which is not there outside a browser (a server rendering the page) */
const Base: typeof HTMLElement =
  typeof HTMLElement === 'undefined' ? (class {} as unknown as typeof HTMLElement) : HTMLElement;

/** The element's own style, put in the page once by `defineIsardMap`: a block that takes its size from the page
 * (give it a height), under any rule of the page (`:where`, no specificity) */
const style = (tag: string) => `:where(${tag}) { display: block; position: relative; }`;

/** A promise and its ends: `ready`, made again for each map */
const deferred = () => {
  let resolve: (map: GeoMap) => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<GeoMap>((ok, ko) => {
    resolve = ok;
    reject = ko;
  });

  // A map that fails is told by `isard-error`, not by an unhandled rejection
  promise.catch(() => undefined);

  return { promise, resolve, reject };
};

export class IsardMapElement extends Base {
  static readonly observedAttributes = Object.keys(ATTRIBUTES);

  #options: GeoMapOptions = {};
  #map: GeoMap | undefined;
  #creating = false;
  /** The map's events listened to: only those the page listens to (`hoverfeature` picks at every move) */
  readonly #listened = new Map<ElementEvent, () => void>();
  #ready = deferred();

  constructor() {
    super();
    // Set on the element before it was upgraded (before `defineIsardMap`): its own properties, hiding the class's
    // accessors, taken through them
    (['options', 'camera'] as const).forEach((name) => {
      if (!Object.hasOwn(this, name)) return;

      const value: unknown = Reflect.get(this, name);

      Reflect.deleteProperty(this, name);
      Reflect.set(this, name, value);
    });
  }

  /** Options read at creation, under those of the attributes: what an attribute cannot say (`sun`, `atmosphere`, the
   * URLs…). Set before the map is created: in the task the element enters the page, or before */
  get options(): GeoMapOptions {
    return this.#options;
  }

  set options(options: GeoMapOptions) {
    this.#options = options;
  }

  /** The map, once created (`isard-load`); undefined before and once the element has left the page */
  get map(): GeoMap | undefined {
    return this.#map;
  }

  /** Resolves with the map once created; rejected if its creation fails */
  get ready(): Promise<GeoMap> {
    return this.#ready.promise;
  }

  /** The camera; set, it moves the map there (the parts given), or is the camera at creation */
  get camera(): Camera | undefined {
    return this.#map?.getCamera();
  }

  set camera(camera: Partial<Camera>) {
    if (this.#map) this.#map.setCamera(camera);
    else this.#options = { ...this.#options, ...camera };
  }

  connectedCallback(): void {
    if (this.#map || this.#creating) return;
    this.#creating = true;
    // Once the task that put it in the page is done: the options set after it (a framework's bindings, a script after
    // `defineIsardMap`) are taken
    queueMicrotask(() => this.#create());
  }

  #create(): void {
    if (!this.isConnected) {
      this.#creating = false;

      return;
    }

    GeoMap.create(this, { ...this.#options, ...this.#attributeOptions() }).then(
      (map) => {
        this.#creating = false;
        // Left the page meanwhile
        if (!this.isConnected) {
          map.destroy();

          return;
        }

        this.#map = map;
        this.#listened.forEach((_, event) => {
          this.#listen(event);
        });
        this.#ready.resolve(map);
        this.dispatchEvent(new CustomEvent('isard-load', { detail: map }));
      },
      (error: unknown) => {
        this.#creating = false;
        this.#ready.reject(error);
        if (!this.dispatchEvent(new CustomEvent('isard-error', { detail: error, cancelable: true }))) return;
        console.error(error);
      },
    );
  }

  disconnectedCallback(): void {
    // Moved in the page (removed, then inserted in the same task): the map stays
    queueMicrotask(() => {
      if (this.isConnected || !this.#map) return;
      this.#listened.forEach((off) => {
        off();
      });
      this.#map.destroy();
      this.#map = undefined;
      // Back in the page, a new map
      this.#ready = deferred();
    });
  }

  attributeChangedCallback(name: string, before: string | null, after: string | null): void {
    const map = this.#map;

    if (!map || before === after || !isAttribute(name)) return;

    const option = ATTRIBUTES[name];
    const value = attributeValue(name, after);

    if (CAMERA.includes(name)) {
      if (value !== undefined) map.setCamera({ [option]: value });

      return;
    }
    if (isLiveOption(option)) LIVE_OPTIONS[option]?.(map, { ...this.#attributeOptions(), [option]: value });
  }

  /** Listens to the map's event `type` once the page listens to `isard-<type>` */
  override addEventListener<K extends keyof IsardMapEventMap>(
    type: K,
    listener: (this: IsardMapElement, event: IsardMapEventMap[K]) => void,
    options?: boolean | AddEventListenerOptions,
  ): void;
  override addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
  override addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | ((event: Event) => void),
    options?: boolean | AddEventListenerOptions,
  ): void {
    super.addEventListener(type, listener as EventListenerOrEventListenerObject, options);

    const event = type.replace(/^isard-/, '');

    if (type.startsWith('isard-') && isMapEvent(event) && !this.#listened.has(event)) {
      this.#listened.set(event, () => undefined);
      this.#listen(event);
    }
  }

  /** The map's event `type` told as `isard-<type>`, if the map is there */
  #listen(type: ElementEvent): void {
    if (!this.#map) return;
    this.#listened.set(
      type,
      this.#map.on(type, (detail) => this.dispatchEvent(new CustomEvent(`isard-${type}`, { detail }))),
    );
  }

  /** The options the attributes give */
  #attributeOptions(): GeoMapOptions {
    // Each value read as its option takes it (`attributeValue`)
    return Object.fromEntries(
      Object.keys(ATTRIBUTES)
        .filter(isAttribute)
        .map((name) => [ATTRIBUTES[name], attributeValue(name, this.getAttribute(name))] as const)
        .filter(([, value]) => value !== undefined),
    ) as GeoMapOptions;
  }
}

/** Registers the element as `tag` (default `isard-map`), once, and puts its style in the page; returns its class. A
 * class registers under one tag only */
export const defineIsardMap = (tag = 'isard-map'): typeof IsardMapElement => {
  if (customElements.get(tag)) return IsardMapElement;
  customElements.define(tag, IsardMapElement);

  addStyle(document, `element:${tag}`, style(tag));

  return IsardMapElement;
};

declare global {
  interface HTMLElementTagNameMap {
    'isard-map': IsardMapElement;
  }
}
