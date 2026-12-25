/** The fake engine's calls as the recorded fixtures write them */
import type { FakeEngine } from '../shared/fakes.ts';

/** Calls of no state (frames, readings of the camera, the map's time which follows the clock) */
const CHATTER = /^(render|frame|get|is|has|camera|tick|poll|take|read|setMapTime|resize|bounds|flying|gpuDevice)/;

/** A call's values as JSON: functions and typed arrays named, numbers rounded */
const value = (v: unknown): unknown => {
  if (typeof v === 'function') return 'fn';
  if (ArrayBuffer.isView(v)) return Array.from(v as unknown as ArrayLike<number>, (n) => Math.round(n * 1e4) / 1e4);
  if (typeof v === 'number') return Number.isNaN(v) ? 'NaN' : Math.round(v * 1e4) / 1e4;
  if (Array.isArray(v)) return v.map(value);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, value(x)]));

  return v ?? null;
};

/** The calls a fake engine got from its call `from` on, one text each */
export const callsOf = (engine: FakeEngine, from = 0): string[] =>
  engine.calls
    .slice(from)
    .filter(([name]) => !CHATTER.test(name))
    .map(([name, args]) => `${name}(${JSON.stringify(value(args)).slice(1, -1)})`);
