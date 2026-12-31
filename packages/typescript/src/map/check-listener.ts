/** What `map.on` is given, checked as it is called: a wrong name would wait for an event nothing sends */

import { EVENTS } from '../generated/element.ts';

/** What to write here for the names MapLibre's pages listen to */
const IN_PLACE_OF: Readonly<Record<string, string>> = {
  load: 'the map is ready once GeoMap.create resolves',
  mousemove: "listen to 'hover'",
  mouseout: "listen to 'leave'",
  zoomend: "listen to 'moveend'",
  rotateend: "listen to 'moveend'",
  pitchend: "listen to 'moveend'",
};

/** Refuses an event the map does not have, and a listener that is no function */
export const checkListener = (type: string, listener: unknown): void => {
  if (!EVENTS.some((event) => event === type)) {
    const instead = Object.hasOwn(IN_PLACE_OF, type) ? `${IN_PLACE_OF[type]}; ` : '';

    throw new Error(`isard: the map has no event '${type}': ${instead}its events: ${EVENTS.join(', ')}`);
  }
  if (typeof listener !== 'function') {
    throw new TypeError(
      `isard: map.on('${type}', listener) needs a function (the features of one layer: map.pickFeature(point, { layers }))`,
    );
  }
};
