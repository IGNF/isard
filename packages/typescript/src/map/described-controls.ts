/**
 * The controls a map's description names by their type (`controls: [{ type: 'scale' }]`), made by `isard/ui`: loaded
 * only for a map that describes some, so that a page without widgets downloads none.
 */

import type { ControlSpec } from 'isard/ui';
import type { GeoMap } from '../map.ts';
import type { Control } from './control.ts';

export type { ControlSpec } from 'isard/ui';

/** A control on the map, with the description it was made from */
export interface DescribedControl {
  spec: ControlSpec;
  control: Control;
}

/** What `isard/ui` exports */
export type Widgets = typeof import('isard/ui');

/** `isard/ui`, if `specs` name a control */
export const widgetsFor = async (specs: readonly ControlSpec[] = []): Promise<Widgets | undefined> =>
  specs.length > 0 ? import('isard/ui') : undefined;

/** Makes the controls of `specs` and puts each in its corner of `map` */
export const placeControls = (map: GeoMap, widgets: Widgets, specs: readonly ControlSpec[]): DescribedControl[] =>
  specs.map((spec) => {
    const { control, position } = widgets.controlOf(spec);

    map.addControl(control, position);

    return { spec, control };
  });
