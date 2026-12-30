/** A control described by its type and options, as a map's description gives it, and the control it makes. */

import { AttributionControl, type AttributionOptions, type Control, type ControlPosition } from 'isard';
import { CoordinatesControl, type CoordinatesOptions } from './coordinates.ts';
import { MinimapControl, type MinimapOptions } from './minimap.ts';
import { NavigationControl, type NavigationOptions } from './navigation.ts';
import { ScaleControl, type ScaleOptions } from './scale.ts';
import { SearchControl, type SearchOptions } from './search.ts';
import { TimeControl, type TimeControlOptions } from './time.ts';

/** A control by its type, the corner it goes in (`position`, default `'top-right'`, the credits' `'bottom-right'`) and
 * the options of its class (`GeoMapOptions.controls`) */
export type ControlSpec =
  | ({ type: 'navigation'; position?: ControlPosition } & NavigationOptions)
  | ({ type: 'scale'; position?: ControlPosition } & ScaleOptions)
  | ({ type: 'search'; position?: ControlPosition } & SearchOptions)
  | ({ type: 'coordinates'; position?: ControlPosition } & CoordinatesOptions)
  | ({ type: 'minimap'; position?: ControlPosition } & MinimapOptions)
  | ({ type: 'time'; position?: ControlPosition } & TimeControlOptions)
  | ({ type: 'attribution'; position?: ControlPosition } & AttributionOptions);

/** The control a description gives, and its corner; an unknown type throws */
export const controlOf = (spec: ControlSpec): { control: Control; position: ControlPosition } => {
  // Each class reads its own options: the type and the position past them are left alone
  const kind: string = spec.type;
  const control = ((): Control => {
    switch (spec.type) {
      case 'navigation':
        return new NavigationControl(spec);
      case 'scale':
        return new ScaleControl(spec);
      case 'search':
        return new SearchControl(spec);
      case 'coordinates':
        return new CoordinatesControl(spec);
      case 'minimap':
        return new MinimapControl(spec);
      case 'time':
        return new TimeControl(spec);
      case 'attribution':
        return new AttributionControl(spec);
      default:
        throw new Error(`isard: no control of type "${kind}"`);
    }
  })();

  return { control, position: spec.position ?? (spec.type === 'attribution' ? 'bottom-right' : 'top-right') };
};
