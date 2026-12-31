/** `<IsardMap>`: the map, created when it mounts, destroyed when it unmounts, its options and events as props */

import {
  type CSSProperties,
  forwardRef,
  type ReactNode,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';
import { LayerOrder } from '../bind/layers.ts';
import { pairOf } from '../engine-loader.ts';
import type { Camera } from '../generated/wasm/isard_webgpu.js';
import { isLiveOption, LIVE_OPTIONS } from '../map/live-options.ts';
import { GeoMap } from '../map.ts';
import type { CameraCenter, CameraTarget, GeoMapOptions, MapEvents } from '../types.ts';
import { defined } from '../util/defined.ts';
import { type Binding, MapContext, propsKey, tellingRefusal, tellRefusal } from './context.ts';

/** The props of the map's events: `onClick` for 'click', `onMoveEnd` for 'moveend'… */
export interface MapEventProps {
  onMoveStart?: (camera: Camera) => void;
  onMove?: (camera: Camera) => void;
  onMoveEnd?: (camera: Camera) => void;
  onResize?: (event: MapEvents['resize']) => void;
  onHover?: (event: MapEvents['hover']) => void;
  onHoverFeature?: (event: MapEvents['hoverfeature']) => void;
  onClick?: (event: MapEvents['click']) => void;
  onRender?: (event: MapEvents['render']) => void;
  onQuality?: (event: MapEvents['quality']) => void;
  onGpuLost?: (event: MapEvents['gpulost']) => void;
  onIdle?: () => void;
  onLeave?: () => void;
  onClipVolume?: (event: MapEvents['clipvolume']) => void;
  onTime?: (event: MapEvents['time']) => void;
  /** Something could not be loaded (the map's 'error'; `onError`: the map itself could not be created) */
  onMapError?: (event: MapEvents['error']) => void;
}

const EVENT_PROPS = {
  onMoveStart: 'movestart',
  onMove: 'move',
  onMoveEnd: 'moveend',
  onResize: 'resize',
  onHover: 'hover',
  onHoverFeature: 'hoverfeature',
  onClick: 'click',
  onRender: 'render',
  onQuality: 'quality',
  onGpuLost: 'gpulost',
  onIdle: 'idle',
  onLeave: 'leave',
  onClipVolume: 'clipvolume',
  onTime: 'time',
  onMapError: 'error',
} as const satisfies Record<keyof MapEventProps, keyof MapEvents>;

export interface IsardMapProps extends Omit<GeoMapOptions, keyof Camera>, MapEventProps {
  /** The camera at creation, then left to the user's gestures */
  center?: CameraCenter | undefined;
  zoom?: number | undefined;
  pitch?: number | undefined;
  bearing?: number | undefined;
  /** A camera the map follows: set again whenever it changes (with `onMove` to keep it in a state) */
  camera?: CameraTarget;
  /** What `onHoverFeature` picks: within `radius` CSS pixels, among `layers` (default every layer) */
  hoverPicking?: GeoMap['hoverPicking'];
  /** The map, once created */
  onLoad?: (map: GeoMap) => void;
  /** The map's creation failed (no WebGPU, the engine not found) */
  onError?: (error: unknown) => void;
  id?: string;
  className?: string;
  style?: CSSProperties;
  /** Layers, markers, popups, panels, effects; drawn once the map is created */
  children?: ReactNode;
}

/** The props that are not options of the map; `camera` and `children` are taken off where the map is created */
const NOT_OPTIONS = [...Object.keys(EVENT_PROPS), 'onLoad', 'onError', 'hoverPicking', 'id', 'className', 'style'];

const isEventProp = (key: string): key is keyof typeof EVENT_PROPS => key in EVENT_PROPS;

const optionsOf = (props: Partial<IsardMapProps>): GeoMapOptions =>
  Object.fromEntries(Object.entries(props).filter(([key]) => !NOT_OPTIONS.includes(key))) as GeoMapOptions;

const sameCamera = (a: Camera, b: CameraTarget): boolean =>
  (b.center === undefined || pairOf(b.center).every((degrees, i) => degrees === a.center[i])) &&
  (b.zoom === undefined || a.zoom === b.zoom) &&
  (b.pitch === undefined || a.pitch === b.pitch) &&
  (b.bearing === undefined || a.bearing === b.bearing);

/** What the components of a new map share */
const bindingOf = (map: GeoMap): Binding => ({ map, order: new LayerOrder(map) });

/** @internal Listens to the events whose prop is given, and to those only: a map listened to for 'hover' or
 * 'hoverfeature' draws and picks at each move of the pointer. The functions may change at each render, the last ones are
 * called */
export const useMapEvents = (map: GeoMap | undefined, props: MapEventProps): void => {
  const latest = useRef(props);
  const given = Object.keys(EVENT_PROPS)
    .filter(isEventProp)
    .filter((prop) => props[prop])
    .join();

  latest.current = props;
  // Listens again when a prop is given or taken away, not when its function changes
  useEffect(() => {
    if (!map) return;

    const offs = given
      .split(',')
      .filter(isEventProp)
      .map((prop) =>
        map.on(EVENT_PROPS[prop], (event) => (latest.current[prop] as ((e: unknown) => void) | undefined)?.(event)),
      );

    return () => {
      offs.forEach((off) => {
        off();
      });
    };
  }, [map, given]);
};

/**
 * A map filling its element (give it a height). Created once mounted, destroyed when unmounted; the options read at
 * creation only (`body`, `preset`, `interactive`, the URLs) need a new `key` to take another value
 */
export const IsardMap = forwardRef<GeoMap | undefined, IsardMapProps>(function IsardMap(props, ref) {
  const element = useRef<HTMLDivElement>(null);
  const latest = useRef(props);
  const applied = useRef<IsardMapProps>(props);
  const [binding, setBinding] = useState<Binding>();
  const map = binding?.map;
  const { camera, hoverPicking } = props;

  latest.current = props;
  useImperativeHandle(ref, () => map, [map]);

  // Created once: StrictMode's second mount and an unmount before the engine is loaded drop the map they started
  useEffect(() => {
    const container = element.current;

    if (!container) return;

    const created: { map?: GeoMap; cancelled: boolean } = { cancelled: false };
    const { camera, center, zoom, pitch, bearing, children: _, ...options } = latest.current;

    GeoMap.create(container, { ...optionsOf(options), ...defined({ center, zoom, pitch, bearing }), ...camera }).then(
      (map) => {
        if (created.cancelled) {
          map.destroy();

          return;
        }

        created.map = map;
        setBinding(bindingOf(map));
        latest.current.onLoad?.(map);
      },
      (error: unknown) => {
        if (created.cancelled) return;
        if (latest.current.onError) latest.current.onError(error);
        else console.error(error);
      },
    );

    return () => {
      created.cancelled = true;
      created.map?.destroy();
      setBinding(undefined);
    };
  }, []);

  useMapEvents(map, props);

  // The options taken again, compared with what the map was given last
  useEffect(() => {
    if (!map) return;

    const last = applied.current;
    const done = new Set<(map: GeoMap, options: GeoMapOptions) => void>();

    applied.current = props;
    Object.keys(LIVE_OPTIONS)
      .filter(isLiveOption)
      .forEach((key) => {
        const apply = LIVE_OPTIONS[key];
        // By value: an object written inline in the JSX, the same from render to render, is not set again over what
        // the application set itself (`map.setGestures`)
        const changed =
          !Object.is(last[key], props[key]) && propsKey({ value: last[key] }) !== propsKey({ value: props[key] });

        if (!apply || done.has(apply) || !changed) return;
        done.add(apply);
        tellingRefusal(map, {}, () => apply(map, props));
      });
  });

  // What `onHoverFeature` picks, given to the map whenever the prop changes
  useEffect(() => {
    if (map) map.hoverPicking = hoverPicking ?? {};
  }, [map, hoverPicking]);

  // A controlled camera: set when the prop changes, unless the map is already there (a gesture reported by `onMove`).
  // Written inline, it is another object at each render: a refusal is told again only when its message changes
  const cameraRefusal = useRef<string>(undefined);

  useEffect(() => {
    if (!camera) cameraRefusal.current = undefined;
    if (!map || !camera) return;
    try {
      if (!sameCamera(map.getCamera(), camera)) map.setCamera(camera);
      cameraRefusal.current = undefined;
    } catch (error) {
      if (cameraRefusal.current !== String(error)) tellRefusal(map, {}, error);
      cameraRefusal.current = String(error);
    }
  }, [map, camera]);

  return (
    <div ref={element} id={props.id} className={props.className} style={props.style}>
      {binding ? <MapContext.Provider value={binding}>{props.children}</MapContext.Provider> : null}
    </div>
  );
});
