/**
 * A clock to set the hour of a day by: its hour hand dragged around the dial (two turns a day, the clock knowing the
 * morning from the evening as the hand goes past noon or midnight), the arrow keys a quarter of an hour, a button
 * letting the day run (an hour a second). The hour, 0 to 24, is given to `onChange` as it changes.
 */

const SVG = 'http://www.w3.org/2000/svg';

/** An element of the dial */
const svg = (name: string, attributes: Record<string, string | number>): SVGElement => {
  const e = document.createElementNS(SVG, name);

  Object.entries(attributes).forEach(([k, v]) => {
    e.setAttribute(k, String(v));
  });

  return e;
};

/** `hh:mm` */
export const clockTime = (hour: number): string => {
  const minutes = Math.round(hour * 60) % (24 * 60);

  return `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;
};

export interface Clock {
  /** Its hour set (the hands moved, `onChange` not called) */
  set(hour: number): void;
  /** Stops the day running and takes the clock away */
  destroy(): void;
}

/** A clock at `hour` in `parent`, `label` before its time (`21 June`) */
export const clock = (
  parent: HTMLElement,
  { hour, label, onChange }: { hour: number; label: string; onChange: (hour: number) => void },
): Clock => {
  const root = document.createElement('div');
  const dial = svg('svg', { viewBox: '-50 -50 100 100', class: 'clock-dial', role: 'slider', tabindex: 0 });
  const hourHand = svg('line', { x1: 0, y1: 6, x2: 0, y2: -24, class: 'clock-hour' });
  const minuteHand = svg('line', { x1: 0, y1: 8, x2: 0, y2: -36, class: 'clock-minute' });
  const sky = svg('text', { x: 0, y: 22, class: 'clock-sky', 'text-anchor': 'middle' });
  const side = document.createElement('div');
  const time = document.createElement('output');
  const play = document.createElement('button');
  const state = { hour, running: 0, last: 0 };

  root.className = 'clock';
  dial.setAttribute('aria-label', 'Hour of the day: drag the hour hand');
  dial.setAttribute('aria-valuemin', '0');
  dial.setAttribute('aria-valuemax', '24');
  dial.append(svg('circle', { r: 46, class: 'clock-face' }));
  // The hours' marks, longer at 12, 3, 6 and 9
  Array.from({ length: 12 }, (_, k) => k).forEach((k) => {
    const a = (k / 12) * 2 * Math.PI;
    const inner = k % 3 === 0 ? 34 : 38;

    dial.append(
      svg('line', {
        x1: inner * Math.sin(a),
        y1: -inner * Math.cos(a),
        x2: 42 * Math.sin(a),
        y2: -42 * Math.cos(a),
        class: 'clock-mark',
      }),
    );
  });
  dial.append(sky, hourHand, minuteHand, svg('circle', { r: 2.5, class: 'clock-pin' }));
  play.type = 'button';
  side.className = 'clock-side';
  side.append(`${label}, `, time, document.createElement('br'), play);
  root.append(dial, side);
  parent.append(root);

  const draw = () => {
    const h = state.hour;

    hourHand.setAttribute('transform', `rotate(${((h % 12) / 12) * 360})`);
    minuteHand.setAttribute('transform', `rotate(${(h % 1) * 360})`);
    // The sun up from 6:00 to 21:30 (a summer day in Paris, whatever the date shown), else the moon
    sky.textContent = h >= 6 && h < 21.5 ? '☀' : '☾';
    time.textContent = clockTime(h);
    dial.setAttribute('aria-valuenow', h.toFixed(2));
    dial.setAttribute('aria-valuetext', clockTime(h));
    play.textContent = state.running ? '❚❚ Pause' : '▶ Run the day';
    play.classList.toggle('on', Boolean(state.running));
  };
  const change = (h: number) => {
    state.hour = ((h % 24) + 24) % 24;
    draw();
    onChange(state.hour);
  };
  const stop = () => {
    cancelAnimationFrame(state.running);
    state.running = 0;
    draw();
  };
  const run = (t: number) => {
    // An hour a second
    if (state.last) change(state.hour + (t - state.last) / 1000);
    state.last = t;
    state.running = requestAnimationFrame(run);
  };

  // The hour hand follows the pointer: the nearest hour to the one shown with the hand at that angle, so that going
  // past 12 goes on into the afternoon (or back into the morning)
  const follow = (event: PointerEvent) => {
    const box = dial.getBoundingClientRect();
    const [x, y] = [event.clientX - box.left - box.width / 2, event.clientY - box.top - box.height / 2];
    const onDial = ((Math.atan2(x, -y) / (2 * Math.PI)) * 12 + 12) % 12;
    const delta = ((onDial - (state.hour % 12) + 18) % 12) - 6;

    // To five minutes
    change(Math.round((state.hour + delta) * 12) / 12);
  };

  dial.addEventListener('pointerdown', (event) => {
    stop();
    dial.setPointerCapture(event.pointerId);
    follow(event);
  });
  dial.addEventListener('pointermove', (event) => {
    if (dial.hasPointerCapture(event.pointerId)) follow(event);
  });
  dial.addEventListener('keydown', (event) => {
    const step = { ArrowUp: 0.25, ArrowRight: 0.25, ArrowDown: -0.25, ArrowLeft: -0.25 }[event.key];

    if (step === undefined) return;
    event.preventDefault();
    stop();
    change(Math.round((state.hour + step) * 4) / 4);
  });
  play.addEventListener('click', () => {
    if (state.running) {
      stop();

      return;
    }
    state.last = 0;
    state.running = requestAnimationFrame(run);
    draw();
  });
  draw();

  return {
    set: (h) => {
      state.hour = h;
      draw();
    },
    destroy: () => {
      stop();
      root.remove();
    },
  };
};
