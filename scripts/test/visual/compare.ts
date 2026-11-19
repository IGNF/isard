/**
 * A picture compared with its baseline (pixelmatch). A case fails when more than `MAX_DIFF` of its pixels differ, a
 * pixel differing past pixelmatch's color threshold `THRESHOLD`; a picture of another size differs entirely.
 */
import pixelmatch from 'pixelmatch';
import { PNG } from 'pngjs';

export const THRESHOLD = 0.1;
export const MAX_DIFF = 0.005;

/** The share of `shot`'s pixels differing from `baseline` (PNGs), and the difference drawn when there is one */
export const compare = (baseline: Buffer, shot: Buffer): { apart: number; diff?: Buffer } => {
  const a = PNG.sync.read(baseline);
  const b = PNG.sync.read(shot);

  if (a.width !== b.width || a.height !== b.height) return { apart: 1 };

  const diff = new PNG({ width: a.width, height: a.height });
  const count = pixelmatch(a.data, b.data, diff.data, a.width, a.height, { threshold: THRESHOLD });

  return { apart: count / (a.width * a.height), ...(count > 0 ? { diff: PNG.sync.write(diff) } : {}) };
};

/** A share as a percentage, three decimals under 0.1 % */
export const percent = (share: number) => `${(share * 100).toFixed(share < 0.001 ? 3 : 2)} %`;
