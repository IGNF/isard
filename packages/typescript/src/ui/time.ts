/** The time control: the map's time shown, a button to run or stop its clock, a slider over its range */

import { stepAtOrBefore } from '../map/module.api.ts';
import type { GeoMap } from '../map.ts';
import type { ClockOptions } from '../types.ts';
import type { Control } from './controls.ts';

export interface TimeControlOptions extends ClockOptions {
  /** The time as the control shows it (default the date and the hour in the page's language) */
  format?: (time: Date) => string;
}

const PLAY =
  '<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M4 2.5v11l9-5.5z"/></svg>';
const PAUSE =
  '<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M4 2.5h3v11H4zm5 0h3v11H9z"/></svg>';

/** Steps of the slider over its range */
const STEPS = 1000;

const dateAndHour = (time: Date): string => time.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });

/** The map's time, run or stopped by a button, set by a slider over the clock's range (`range` sets it, with `speed`,
 * `loop`, `steps` and `hold`, as `GeoMap.play` does); given steps, the slider moves from one to the next, as many
 * notches as steps; without a range, the slider is hidden */
export class TimeControl implements Control {
  private readonly options: TimeControlOptions;
  private stopListening: (() => void) | undefined;

  constructor(options: TimeControlOptions = {}) {
    this.options = options;
  }

  onAdd(map: GeoMap): HTMLElement {
    const { format = dateAndHour, speed, range, loop, steps, hold } = this.options;
    const element = document.createElement('div');
    const button = document.createElement('button');
    const slider = document.createElement('input');
    const label = document.createElement('span');

    map.setClock({
      ...(speed !== undefined ? { speed } : {}),
      ...(range ? { range } : {}),
      ...(loop !== undefined ? { loop } : {}),
      ...(steps !== undefined ? { steps } : {}),
      ...(hold !== undefined ? { hold } : {}),
    });
    element.className = 'isard-ctrl isard-ctrl-group isard-ctrl-time';
    button.type = 'button';
    button.addEventListener('click', () => (map.isPlaying() ? map.pause() : map.play()));
    slider.type = 'range';
    slider.min = '0';
    slider.max = String(STEPS);
    slider.setAttribute('aria-label', 'Time');
    slider.addEventListener('input', () => {
      const { range: span, steps: notches } = map.getClock();
      const notch = notches[Number(slider.value)];

      if (notches.length > 0 && notch) {
        map.setTime(notch);

        return;
      }
      if (!span) return;

      const [start, end] = span;

      map.setTime(Number(start) + ((Number(end) - Number(start)) * Number(slider.value)) / STEPS);
    });
    label.className = 'isard-ctrl-time-label';
    label.setAttribute('aria-live', 'off');
    element.append(button, slider, label);

    const update = () => {
      const time = map.getTime();
      const playing = map.isPlaying();
      const { range: span, steps: notches } = map.getClock();

      button.innerHTML = playing ? PAUSE : PLAY;
      button.title = playing ? 'Pause' : 'Play';
      button.setAttribute('aria-label', button.title);
      label.textContent = format(time);
      // The date said by a screen reader, not the slider's number
      slider.setAttribute('aria-valuetext', label.textContent);
      slider.hidden = !span;
      // Given steps: a notch each, the last one at or before the time (the first before them all)
      slider.max = String(notches.length > 0 ? notches.length - 1 : STEPS);
      if (notches.length > 0) {
        slider.value = String(stepAtOrBefore(Float64Array.from(notches, Number), time));
      } else if (span) {
        const [start, end] = span;
        const along = (Number(time) - Number(start)) / Math.max(1, Number(end) - Number(start));

        slider.value = String(Math.round(along * STEPS));
      }
    };

    this.stopListening = map.on('time', update);
    update();

    return element;
  }

  onRemove(): void {
    this.stopListening?.();
    this.stopListening = undefined;
  }
}
