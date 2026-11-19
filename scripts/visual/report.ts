/**
 * A case's picture judged against its baseline, and what the tests print: a line per case as it ends, then a summary
 * that says what passed, what to look at and where.
 *
 * A case fails when more than `MAX_DIFF` of its pixels differ from its baseline (pixelmatch, color threshold
 * `THRESHOLD`), when it reached an origin it may not (a closed network) or when its Content Security Policy refused
 * something. Requests without fixture, page errors and a page not done in time are warnings: the pixels decide.
 */
import { copyFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import pixelmatch from 'pixelmatch';
import { PNG } from 'pngjs';
import type { Case } from './cases.ts';
import type { Drawn } from './draw.ts';
import type { Traffic } from './fixtures.ts';

/** pixelmatch's color threshold, and the share of differing pixels that fails */
const THRESHOLD = 0.1;
export const MAX_DIFF = 0.005;

/** A case's outcome */
export interface Result {
  name: string;
  /** `ok`: alike; `fail`: differs, or broke a rule; `written`: a baseline (re)written; `drawn`: a version drawn
   * without comparing (`--update`); `skipped`: not drawn */
  status: 'ok' | 'fail' | 'written' | 'drawn' | 'skipped';
  /** The share of pixels differing from the baseline (1: another size, or no baseline) */
  apart?: number;
  seconds?: number;
  /** Why it failed */
  reasons: string[];
  /** What does not fail it but may explain a difference */
  warnings: string[];
  /** The requests answered from the fixtures, and their bytes */
  requests?: number;
  bytes?: number;
  /** The URLs without fixture, answered 404 */
  missing: string[];
}

/** The share of pixels of `shot` differing from `baseline`; the difference written to `diffPath` when there is one */
const apartFrom = (baseline: Buffer, shot: Buffer, diffPath: string): number => {
  const a = PNG.sync.read(baseline);
  const b = PNG.sync.read(shot);

  if (a.width !== b.width || a.height !== b.height) return 1;

  const diff = new PNG({ width: a.width, height: a.height });
  const count = pixelmatch(a.data, b.data, diff.data, a.width, a.height, { threshold: THRESHOLD });

  if (count > 0) writeFileSync(diffPath, PNG.sync.write(diff));

  return count / (a.width * a.height);
};

/**
 * `test`'s outcome from what it drew and asked for; with `update`, its baseline written instead (an example's own:
 * its versions never write it). A failure leaves its picture, the baseline and their difference in `out`:
 * `<name>.png`, `<name>.baseline.png`, `<name>.diff.png`
 */
export const judge = (
  test: Case,
  drawn: Drawn,
  traffic: Traffic,
  { baselines, out, update }: { baselines: string; out: string; update: boolean },
): Result => {
  const baseline = join(baselines, `${test.base}.png`);
  const warnings = [
    drawn.timedOut ? 'not done in time: taken as it was' : '',
    traffic.missing.size
      ? `${traffic.missing.size} requests without fixture, answered 404 (${[...traffic.missing][0]?.slice(0, 120)})`
      : '',
    drawn.errors.length ? `page error: ${drawn.errors[0]}` : '',
  ].filter(Boolean);
  const common = {
    name: test.name,
    seconds: drawn.seconds,
    warnings,
    requests: traffic.requests,
    bytes: traffic.bytes,
    missing: [...traffic.missing],
  };

  if (update) {
    if (!test.variant) writeFileSync(baseline, drawn.shot);

    return { ...common, status: test.variant ? 'drawn' : 'written', reasons: [] };
  }
  if (!existsSync(baseline)) {
    // What it drew, to look at before writing it as its baseline
    writeFileSync(join(out, `${test.name}.png`), drawn.shot);

    return { ...common, status: 'fail', apart: 1, reasons: ['no baseline: write it with --update'] };
  }

  const apart = apartFrom(readFileSync(baseline), drawn.shot, join(out, `${test.name}.diff.png`));
  const reasons = [
    apart > MAX_DIFF ? `${percent(apart)} of the pixels differ (at most ${percent(MAX_DIFF)})` : '',
    drawn.leaked.length ? `${drawn.leaked.length} requests off its network (${drawn.leaked[0]?.slice(0, 120)})` : '',
    drawn.refused.length ? `${drawn.refused.length} refused by its Content Security Policy (${drawn.refused[0]})` : '',
  ].filter(Boolean);

  if (reasons.length) {
    writeFileSync(join(out, `${test.name}.png`), drawn.shot);
    copyFileSync(baseline, join(out, `${test.name}.baseline.png`));
  }

  return { ...common, status: reasons.length ? 'fail' : 'ok', apart, reasons };
};

const percent = (share: number) => `${(share * 100).toFixed(share < 0.001 ? 3 : 2)} %`;

const MARKS: Record<Result['status'], string> = { ok: '✓', fail: '✗', written: '✎', drawn: '·', skipped: '–' };

/** A case's line, as it ends: its mark, name, pixels apart, time, data served, and a reason or a warning */
export const line = (result: Result, done: number, total: number) => {
  const count = `[${String(done).padStart(String(total).length)}/${total}]`;
  const apart = result.apart === undefined ? '' : percent(result.apart);
  const seconds = result.seconds === undefined ? '' : `${result.seconds.toFixed(1)} s`;
  const data = result.requests === undefined ? '' : `${result.requests} req ${megabytes(result.bytes ?? 0)}`;
  const why = result.reasons[0] ?? (result.warnings.length ? `(${result.warnings.join('; ')})` : '');

  return `${count} ${MARKS[result.status]} ${result.name.padEnd(32)} ${apart.padStart(9)} ${seconds.padStart(7)} ${data.padStart(16)}  ${why}`;
};

const megabytes = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`;

/** The summary after every case: counts, the failures and where their pictures are, the warnings to look at */
export const summary = (
  results: Result[],
  { out, root, seconds, jobs }: { out: string; root: string; seconds: number; jobs: number },
) => {
  const of = (status: Result['status']) => results.filter((r) => r.status === status);
  const failed = of('fail');
  const warned = results.filter((r) => r.status !== 'fail' && r.warnings.length);
  const slowest = [...results].sort((a, b) => (b.seconds ?? 0) - (a.seconds ?? 0)).slice(0, 3);
  const time =
    seconds >= 60 ? `${Math.floor(seconds / 60)} min ${Math.round(seconds % 60)} s` : `${seconds.toFixed(0)} s`;
  const lines = [
    '',
    `Visual tests: ${results.length} cases in ${time}, ${jobs} at once`,
    `  ✓ ${of('ok').length} alike (at most ${percent(MAX_DIFF)} of the pixels apart from their baseline)`,
    ...(of('written').length ? [`  ✎ ${of('written').length} baselines written`] : []),
    ...(of('drawn').length ? [`  · ${of('drawn').length} versions drawn, not compared (--update)`] : []),
    ...(of('skipped').length ? [`  – ${of('skipped').length} left out`] : []),
    `  ✗ ${failed.length} failed`,
    ...failed.flatMap((r) => [`      ${r.name}: ${r.reasons.join('; ')}`]),
    ...(failed.length
      ? [
          `    their pictures: ${relative(root, out)}/<name>.png (drawn now), <name>.baseline.png, <name>.diff.png (red: the pixels apart)`,
          `    meant to change? bun run test:visual ${[...new Set(failed.map((r) => r.name.split('.')[0]))].join(' ')} --update`,
        ]
      : []),
    ...(warned.length ? [`  ! ${warned.length} with warnings, not failing:`] : []),
    ...warned.map((r) => `      ${r.name}: ${r.warnings.join('; ')}`),
    `  slowest: ${slowest.map((r) => `${r.name} ${(r.seconds ?? 0).toFixed(1)} s`).join(', ')}`,
  ];

  return lines.join('\n');
};
