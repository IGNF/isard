/**
 * Controls: elements in a corner of the map. A control is anything with `onAdd` and `onRemove`, as in MapLibre, so
 * applications write their own; isard's are in `isard/ui`, the credits in `attribution-control.ts`.
 */

import type { GeoMap } from '../map.ts';

export type ControlPosition = 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right';

export interface Control {
  /** Builds the control's element; the map puts it in its corner */
  onAdd(map: GeoMap): HTMLElement;
  /** Cleans up (listeners); the map removes the element */
  onRemove(map: GeoMap): void;
}

/** A control's button, drawn as isard's own in an element of class `isard-ctrl-group`: its label read by screen readers
 * and shown as its tooltip, `icon` its HTML */
export const controlButton = (
  className: string,
  label: string,
  icon: string,
  onClick: () => void,
): HTMLButtonElement => {
  const element = document.createElement('button');

  element.type = 'button';
  element.className = className;
  element.title = label;
  element.setAttribute('aria-label', label);
  element.innerHTML = icon;
  element.addEventListener('click', onClick);

  return element;
};
