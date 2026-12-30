/**
 * The controls a map's description names by their type (`controls: [{ type: 'scale' }]`), made by `isard/ui`: loaded
 * only for a map that describes some: a bundler that splits dynamic imports leaves it out of a page without widgets.
 */

import type { ControlSpec } from 'isard/ui';
import type { Control, ControlPosition } from './control.ts';

export type { ControlSpec } from 'isard/ui';

/** A control, the corner it goes in and the description it was made from */
export interface DescribedControl {
  spec: ControlSpec;
  control: Control;
  position: ControlPosition;
}

/** What `isard/ui` exports */
export type Widgets = typeof import('isard/ui');

/** `isard/ui` in the page: `loaded` once a map has asked for it */
export const widgetsModule: { loaded: Widgets | undefined; load: () => Promise<Widgets> } = {
  loaded: undefined,
  load: async () => {
    widgetsModule.loaded ??= await import('isard/ui');

    return widgetsModule.loaded;
  },
};

/** The controls of `specs`, each with its corner, on no map yet; one of an unknown type throws */
export const makeControls = (widgets: Widgets | undefined, specs: readonly ControlSpec[]): DescribedControl[] =>
  widgets ? specs.map((spec) => ({ spec, ...widgets.controlOf(spec) })) : [];
