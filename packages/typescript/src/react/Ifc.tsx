/** `<Ifc>`: an IFC file read in a worker (`loadIfc`), its storeys meshed there one after the other, each a models layer */

import { type ReactNode, useEffect, useRef } from 'react';
import type { IfcModel, IfcOptions, IfcStorey } from '../city/ifc.ts';
import type { ModelLayer } from '../city/models.api.ts';
import type { ModelInstance } from '../types.api.ts';
import { Layer } from './Layer.tsx';
import { useLoaded, useLoadedEvent } from './sources.ts';

export interface IfcProps {
  /** The file's URL */
  url: string;
  /** Where it stands: by default its own place (`model.place`: its map conversion or its site) */
  instance?: ModelInstance;
  /** What the altitude is above: `'sea'` (its own place's height above the sea, the default with its own place) or
   * `'ground'` (on the relief: its own place's height left out; the default with an `instance`) */
  altitudeReference?: 'ground' | 'sea';
  /** Hidden: its storeys' layers kept, without instances */
  hidden?: boolean;
  /** The storeys shown, from the lowest up to this one (its index in `model.storeys`); all by default */
  upTo?: number;
  /** Where web-ifc is taken from (`IfcOptions.webIfc`) */
  webIfc?: IfcOptions['webIfc'];
  /** The model, once read: its elements, its storeys, its properties */
  onLoad?: (model: IfcModel) => void;
  /** Each storey's layer, once added, with its storey and the model: to pick its elements, highlight one
   * (`setHighlight`), read their properties (`model.properties`) */
  onLayer?: (layer: ModelLayer, storey: IfcStorey, model: IfcModel) => void;
}

/** A storey meshed in the worker, then its layer */
const Storey = ({
  model,
  index,
  instances,
  altitudeReference,
  onLayer,
}: {
  model: IfcModel;
  index: number;
  instances: ModelInstance[];
  altitudeReference: 'ground' | 'sea';
  onLayer: ((layer: ModelLayer, storey: IfcStorey, model: IfcModel) => void) | undefined;
}): ReactNode => {
  const storey = model.storeys[index];
  const data = useLoaded(storey && `${storey.id}`, () => storey?.load() ?? Promise.reject(new Error('no storey')));

  if (!data || !storey) return null;

  return (
    <Layer<Record<string, unknown>, 'models'>
      type="models"
      data={data}
      instances={instances}
      altitudeReference={altitudeReference}
      onLayer={(layer) => onLayer?.(layer, storey, model)}
    />
  );
};

/**
 * An IFC model on the map: read when mounted (again when its URL changes), its storeys shown as they are meshed, from
 * the lowest up, the file closed when unmounted. Placed by its own georeferencing unless `instance` says where
 */
export const Ifc = ({
  url,
  instance,
  altitudeReference,
  hidden,
  upTo = Number.POSITIVE_INFINITY,
  webIfc,
  onLoad,
  onLayer,
}: IfcProps): ReactNode => {
  // Read once a URL, the file closed in its worker when the model goes
  const model = useLoaded(
    url,
    async () => {
      const { loadIfc } = await import('../city/ifc.ts');

      return loadIfc(url, webIfc === undefined ? {} : { webIfc });
    },
    { dispose: (gone) => gone.close() },
  );

  useLoadedEvent(model, onLoad);

  if (!model) return null;

  const place = model.place;
  const reference = altitudeReference ?? (instance || !place ? 'ground' : 'sea');
  const own = place && {
    lonLat: place.lonLat,
    heading: place.heading,
    ...(reference === 'sea' && { altitude: place.elevation }),
  };
  const at = instance ?? own;

  return model.storeys.map((storey, index) => (
    <Storey
      key={storey.id}
      model={model}
      index={index}
      instances={hidden || !at || index > upTo ? [] : [at]}
      altitudeReference={reference}
      onLayer={onLayer}
    />
  ));
};

/** Calls `callback` at each of the browser's frames while mounted (an animation: a turning globe, a scene of your
 * own), with the frame's time in milliseconds; the callback may change at each render */
export const useFrame = (callback: (time: number) => void): void => {
  const latest = useRef(callback);

  latest.current = callback;
  useEffect(() => {
    const loop = { frame: 0 };
    const tick = (time: number) => {
      latest.current(time);
      loop.frame = requestAnimationFrame(tick);
    };

    loop.frame = requestAnimationFrame(tick);

    return () => cancelAnimationFrame(loop.frame);
  }, []);
};
