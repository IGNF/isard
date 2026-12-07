/** Street level in React: a photo standing where it was taken (`<Photo>`), panoramas to walk through (`<Panoramas>`),
 * the eye at street level (`<FirstPerson>`), each while mounted */

import { type ReactNode, useContext, useEffect } from 'react';
import type { ModelLayer } from '../city/models.api.ts';
import type { PanoramaOptions, Panoramas as PanoramasHandle } from '../imagery/panoramas.ts';
import type { PhotoOptions } from '../imagery/photos.ts';
import type { FirstPersonView, LonLat } from '../types.ts';
import { SwipeContext, useMap, useStableOptions } from './context.ts';
import { useLoaded, useLoadedEvent } from './sources.ts';

export type PhotoProps = PhotoOptions & {
  /** Its layer, once added */
  onLayer?: (layer: ModelLayer) => void;
};

/** A photo standing where it was taken, facing its way (`map.addPhoto`): added again when its options change (compared
 * by value), removed when unmounted; in a `<Swipe>`, on its side of the line */
export const Photo = ({ onLayer, ...options }: PhotoProps): ReactNode => {
  const map = useMap();
  const swipe = useContext(SwipeContext);
  const stable = useStableOptions(options);
  const layer = useLoaded(map && stable, () => map?.addPhoto(stable) ?? Promise.reject(new Error('no map')), {
    dispose: (gone) => gone.remove(),
  });

  useLoadedEvent(layer, onLayer);
  // On its side of the swipe around while there
  useEffect(() => {
    if (!layer || !swipe) return;
    swipe.set(layer);

    return () => swipe.unset(layer);
  }, [layer, swipe]);

  return null;
};

export type PanoramasProps = PanoramaOptions & {
  /** Walked through from the start (`enter`): at the panorama of this index, or the one nearest to a position */
  enter?: { index?: number; near?: LonLat };
  /** The panoramas, once loaded (and entered) */
  onLoad?: (panoramas: PanoramasHandle) => void;
};

/** Panoramas on the map (`map.addPanoramas`): loaded again when their options change (compared by value), removed when
 * unmounted (the walk ended, the eye back above the map) */
export const Panoramas = ({ enter, onLoad, ...options }: PanoramasProps): ReactNode => {
  const map = useMap();
  const stable = useStableOptions(options);
  const panoramas = useLoaded(
    map && stable,
    async () => {
      if (!map) throw new Error('no map');

      const added = await map.addPanoramas(stable);

      if (enter) await added.enter(enter);

      return added;
    },
    { dispose: (gone) => gone.remove() },
  );

  useLoadedEvent(panoramas, onLoad);

  return null;
};

/** The eye at street level while mounted (`map.setFirstPerson`), a drag turning it; turning around a point again when
 * unmounted */
export const FirstPerson = (view: FirstPersonView): ReactNode => {
  const map = useMap();
  const stable = useStableOptions(view);

  useEffect(() => {
    if (!map) return;
    map.setFirstPerson(stable);

    return () => map.setFirstPerson(undefined);
  }, [map, stable]);

  return null;
};
