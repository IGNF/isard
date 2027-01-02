/**
 * Measures the current checkout against main, as every change of the drawing is before it is merged
 * (docs/contribute/domain.md): main built apart, the same `bun run perf` on both, the runs alternated, then a table of
 * before and after with a verdict per number. Not a test: a measure, on this machine, while nothing else runs.
 *
 *   bun run perf:main                      the examples `bun run perf` measures by default, two runs
 *   bun run perf:main vector-3d globe      only these
 *   bun run perf:main --runs=3             three runs of each side (the more, the narrower the noise)
 *   bun run perf:main --profile            `bun run profile <examples> --parts` too, after each perf; both sides built
 *                                          with PROFILE=1 (the engines keep their names): their CPU and GPU time per
 *                                          phase join the table
 *   bun run perf:main --headed             in a window on both sides (`--angle=…` passed on as well)
 *   bun run perf:main --uncapped           frames unbounded on both sides (no vsync, no frame rate limit): the cost of a
 *                                          frame compared past the display's rate
 *   bun run perf:main --no-build           the checkout as it is built (main is still built when it moved)
 *   bun run perf:main --build-only         build main (and the checkout) and stop: no measure, no quiet machine needed
 *   bun run perf:main --force              measure although the machine is busy (a game, a high load): numbers suspect
 *   bun run perf:main --max-load=6         the busy threshold of the 1-minute load average (see `maxLoad`)
 *   bun run perf:main --base=6e007266      against that commit rather than origin/main: a merged change measured
 *                                          again (the checkout at its merge commit, the base at the one before)
 *
 * What it does, in order:
 *
 * 1. The lock every measure on the machine takes (`scripts/shared/measure-lock.ts`), waited for while another runs.
 * 2. A quiet machine: it refuses while a build runs (`BUILDS`), and stops, unless `--force`, while
 *    a game is played (`GAMES`, over `IDLE_GAME_CPU`: a launcher left open is not), a laptop's battery is nearly empty
 *    (`lowBattery`) or the 1-minute load average is over `maxLoad`. The game and the battery are checked again before
 *    each measure: what changed meanwhile voids the numbers, and it stops.
 * 3. Main built apart: a worktree of origin/main (fetched) in `$TMPDIR/isard-perf/main`, out of the repository (the
 *    IDE does not index it), `bun install --frozen-lockfile` and `bun run build` there, its Cargo target beside it.
 *    The commit built is kept in `main.built`: reused while main has not moved, built again when it has. The checkout
 *    is built with `bun run build` unless `--no-build`.
 * 4. The runs alternated: run 1 the checkout then main, run 2 main then the checkout, and so on (what warms the
 *    machine is shared).
 * 5. The table, then a conclusion and the report's path (`$TMPDIR/isard-perf/reports/`: the table in Markdown, for a
 *    PR's body, and every run's output).
 *
 * Reading the output:
 *
 *   example    metric                  main  branch  diff  noise  verdict
 *   vector-3d  fps                       58      59    +1      3  within noise
 *   vector-3d  main thread (ms/frame)   6.3     7.5  +1.2    0.5  WORSE
 *
 *   slower: vector-3d main thread +1.2 ms/frame beyond noise (0.5)
 *
 * - main, branch: the median over the runs of each side (the numbers of `perf.ts`, whose header says what each is).
 * - noise: what a difference must exceed to count: the spread (largest minus smallest) between the runs of either
 *   side, never under the metric's floor (`METRICS`: what two runs of the same build differ by, a frame's worth).
 * - verdict: within noise, not decided (a difference over the floor, hidden by runs of a side more than twice the floor
 *   apart: run again with more `--runs`), better, or WORSE (in the metric's bad direction: fewer fps, more milliseconds, more frames
 *   drawn left alone); `only on main` / `only on the branch` when an example was measured on one side only.
 * - The conclusion: `no path slower`, or each WORSE row. A slower path is understood and fixed, or written in the PR
 *   with its reason.
 * - The exit code says whether the measure was taken, not its verdict: 0 with a WORSE row too, 1 when an example gave no
 *   number, a page threw or a build failed.
 */
import { existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, homedir, loadavg, tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { $ } from 'bun';
import { readArgs } from '../shared/args.ts';
import { takeMeasureLock } from '../shared/measure-lock.ts';
import { median } from '../shared/stats.ts';
import { PERF_EXAMPLES } from './examples.ts';

/** A number of `perf.ts` or `profile.ts`, how it is read and what a difference must exceed to count */
export interface Metric {
  name: string;
  unit: string;
  better: 'lower' | 'higher';
  /** What two runs of the same build differ by: a difference within it is noise, whatever the runs' spread */
  floor: number;
  digits: number;
}

/**
 * The floors: what repeated runs of one build differ by on a quiet Mac, a frame's worth for the worst frame (16.7 ms
 * at 60 Hz), a tile arriving late for the frames drawn left alone. Set from main against itself (2026-11-20, four runs
 * a side, WebGPU, Apple M5): p95 within 0.1 ms, draws within 6 a frame, frames left alone 0 (180 a playing flow),
 * the main thread within 0.4 ms (measured before perf:main held the CPU clock with a constant one-core load), the
 * heap alive after a collection within 26 MB (vector-night; vector-3d's the same). Since 2026-12-15 the heap is V8's
 * objects alone (pointcloud-potree's runs within 0.2 MB) and the ArrayBuffers' memory a metric of its own, which jumps
 * by 33 MB between runs of one build (86, 91, 119 MB). Raise one when the same build's runs keep differing more.
 */
export const METRICS: Metric[] = [
  { name: 'fps', unit: '', better: 'higher', floor: 3, digits: 0 },
  { name: 'frame p95', unit: 'ms', better: 'lower', floor: 0.5, digits: 1 },
  { name: 'worst frame', unit: 'ms', better: 'lower', floor: 17, digits: 0 },
  { name: 'long tasks', unit: '', better: 'lower', floor: 2, digits: 0 },
  { name: 'long tasks time', unit: 'ms', better: 'lower', floor: 100, digits: 0 },
  { name: 'heap', unit: 'MB', better: 'lower', floor: 10, digits: 0 },
  { name: 'buffers', unit: 'MB', better: 'lower', floor: 40, digits: 0 },
  { name: 'draws/frame', unit: '', better: 'lower', floor: 10, digits: 0 },
  { name: 'main thread', unit: 'ms/frame', better: 'lower', floor: 0.5, digits: 1 },
  { name: 'frames left alone', unit: '', better: 'lower', floor: 5, digits: 0 },
  { name: 'frames zoomed out', unit: '', better: 'lower', floor: 5, digits: 0 },
];

/** `profile.ts`'s times per phase (`pan CPU p50`): the engine's CPU and the GPU a frame, a few tenths of noise */
const PHASE_METRIC = (name: string): Metric => ({ name, unit: 'ms', better: 'lower', floor: 0.3, digits: 1 });

export const metricOf = (name: string): Metric => METRICS.find((m) => m.name === name) ?? PHASE_METRIC(name);

/** A number read from a run's output */
export interface Sample {
  example: string;
  metric: string;
  value: number;
}

/** `perf.ts`'s drag line: `<label> 58 fps p95 20.1 ms max 48 ms long tasks 2 (130 ms) heap 85 MB draws/frame 40
 * main thread 6.2 ms/frame` (the label may hold a space: a features' page) */
const DRAG_LINE =
  /^(\S.*?)\s+(\d+) fps\s+p95\s+([\d.]+) ms\s+max\s+(\d+) ms\s+long tasks\s+(\d+) \((\d+) ms\)\s+heap (\d+) MB(?:\s+buffers (\d+) MB)?\s+draws\/frame (\d+)\s+main thread ([\d.]+) ms\/frame/;
/** Its next line: `left alone 3 s: frames drawn 0`, `, zoomed out 0` for the streets' wind */
const IDLE_LINE = /^\s+left alone [\d.]+ s: frames drawn (-?\d+)(?:, zoomed out (-?\d+))?/;

/** The numbers of a `bun run perf` output, per example; lines of anything else ignored */
export const parsePerf = (output: string): Sample[] => {
  const lines = output.split('\n');

  return lines.flatMap((line, i) => {
    const drag = DRAG_LINE.exec(line);

    if (!drag) return [];

    const [, example = '', ...values] = drag;
    // The drag line's numbers in METRICS' order, `buffers` absent from an output older than it
    const names = METRICS.slice(0, 9).map((m) => m.name);
    // The idle line follows, a `--report` line possibly between
    const idle = lines
      .slice(i + 1, i + 3)
      .map((l) => IDLE_LINE.exec(l))
      .find((m) => m !== null);
    const idleSamples = [
      ['frames left alone', idle?.[1]],
      ['frames zoomed out', idle?.[2]],
    ].flatMap(([metric = '', value]) => (value === undefined ? [] : [{ example, metric, value: Number(value) }]));

    const dragSamples = names.flatMap((metric, j) =>
      values[j] === undefined ? [] : [{ example, metric, value: Number(values[j]) }],
    );

    return [...dragSamples, ...idleSamples];
  });
};

/** `profile.ts`'s phase line: `  pan  60  60  16.7/18.2  35  9  20  140  2.1/3.4  4.0/5.1  240` (GPU `–` without
 * timestamps) */
const PHASE_LINE =
  /^ {2}(\S.*?)\s+\d+\s+\d+\s+\S+\s+\d+\s+\d+\s+\d+\s+-?\d+\s+([\d.]+)\/[\d.]+\s+(?:([\d.]+)\/[\d.]+|–)\s+\d+\s*$/;

/** The CPU and GPU medians per phase of a `bun run profile` output, per page */
export const parseProfile = (output: string): Sample[] =>
  output.split('\n').reduce<{ page: string; samples: Sample[] }>(
    ({ page, samples }, line) => {
      const phase = PHASE_LINE.exec(line);

      if (phase) {
        const [, name = '', cpu, gpu] = phase;
        const own = [
          [`${name} CPU p50`, cpu],
          [`${name} GPU p50`, gpu],
        ].flatMap(([metric = '', value]) =>
          value === undefined ? [] : [{ example: page, metric, value: Number(value) }],
        );

        return { page, samples: [...samples, ...own] };
      }

      // A page's title line: its name, `(no GPU timing…)` after it
      const title = /^(\S+)(?: \(no GPU timing.*\))?$/.exec(line);

      return { page: title?.[1] ?? page, samples };
    },
    { page: '', samples: [] },
  ).samples;

export type Verdict = 'within noise' | 'not decided' | 'better' | 'WORSE' | 'only on main' | 'only on the branch';

/** A row of the table: an example's metric on both sides */
export interface Row {
  example: string;
  metric: Metric;
  main?: number;
  branch?: number;
  diff?: number;
  noise: number;
  verdict: Verdict;
}

const spreadOf = (values: number[]) => (values.length ? Math.max(...values) - Math.min(...values) : 0);

/** A metric's verdict: its difference of medians against the noise (the runs' spread on either side, or its floor) */
export const compare = (example: string, metric: Metric, main: number[], branch: number[]): Row => {
  const [m, b] = [median(main), median(branch)];
  const noise = Math.max(metric.floor, spreadOf(main), spreadOf(branch));

  if (m === undefined)
    return { example, metric, ...(b === undefined ? {} : { branch: b }), noise, verdict: 'only on the branch' };
  if (b === undefined) return { example, metric, main: m, noise, verdict: 'only on main' };

  const diff = b - m;
  const worse = metric.better === 'lower' ? diff > 0 : diff < 0;
  const beyond: Verdict = worse ? 'WORSE' : 'better';
  // Over the floor, but the runs of a side differ by more: one of them was disturbed, and may hide a slower path
  const hidden: Verdict = Math.abs(diff) > metric.floor && noise > 2 * metric.floor ? 'not decided' : 'within noise';
  const verdict: Verdict = Math.abs(diff) <= noise ? hidden : beyond;

  return { example, metric, main: m, branch: b, diff, noise, verdict };
};

/** Every example and metric measured on either side, in the order first met */
export const compareAll = (main: Sample[], branch: Sample[]): Row[] => {
  const keys = [...new Set([...main, ...branch].map((s) => `${s.example}\t${s.metric}`))];
  const values = (samples: Sample[], key: string) =>
    samples.filter((s) => `${s.example}\t${s.metric}` === key).map((s) => s.value);

  return keys.map((key) => {
    const [example = '', metric = ''] = key.split('\t');

    return compare(example, metricOf(metric), values(main, key), values(branch, key));
  });
};

const format = (value: number | undefined, digits: number, signed = false) =>
  value === undefined ? '–' : `${signed && value > 0 ? '+' : ''}${value.toFixed(digits)}`;

const HEADER = ['example', 'metric', 'main', 'branch', 'diff', 'noise', 'verdict'];

const cells = (r: Row) => [
  r.example,
  r.metric.unit ? `${r.metric.name} (${r.metric.unit})` : r.metric.name,
  format(r.main, r.metric.digits),
  format(r.branch, r.metric.digits),
  format(r.diff, r.metric.digits, true),
  format(r.noise, r.metric.digits),
  r.verdict,
];

/** The rows aligned: the names left, the numbers right */
export const textTable = (rows: Row[]): string => {
  const table = [HEADER, ...rows.map(cells)];
  const widths = HEADER.map((_, c) => Math.max(...table.map((row) => (row[c] ?? '').length)));

  return table
    .map((row) =>
      row
        .map((cell, c) => (c < 2 || c === 6 ? cell.padEnd(widths[c] ?? 0) : cell.padStart(widths[c] ?? 0)))
        .join('  ')
        .trimEnd(),
    )
    .join('\n');
};

/** The rows as a Markdown table, the numbers right-aligned, WORSE in bold */
export const markdownTable = (rows: Row[]): string =>
  [
    `| ${HEADER.join(' | ')} |`,
    '| --- | --- | ---: | ---: | ---: | ---: | --- |',
    ...rows.map((r) => {
      const row = cells(r);

      return `| ${row.slice(0, 6).join(' | ')} | ${r.verdict === 'WORSE' ? '**WORSE**' : r.verdict} |`;
    }),
  ].join('\n');

/** The examples a side gave no number for: `main` or `branch`, the other one having some */
export const lost = (rows: Row[], side: 'main' | 'branch'): string[] =>
  [...new Set(rows.map((r) => r.example))].filter((example) =>
    rows.every((r) => r.example !== example || r[side] === undefined),
  );

/** One line: no path slower, or each slower one beyond its noise; what could not be compared is named after it */
export const conclusion = (rows: Row[]): string => {
  if (!rows.length) return 'nothing measured: no number read from the outputs';

  const alone = [
    ...lost(rows, 'main').map((example) => `${example} (not on main)`),
    ...lost(rows, 'branch').map((example) => `${example} (not on the branch)`),
  ];

  return `${comparison(rows)}${alone.length ? `; not compared: ${alone.join(', ')}` : ''}`;
};

const comparison = (rows: Row[]): string => {
  const worse = rows.filter((r) => r.verdict === 'WORSE');
  const better = rows.filter((r) => r.verdict === 'better').length;

  const undecided = rows.filter((r) => r.verdict === 'not decided').length;
  const hidden = undecided ? `, ${undecided} not decided: run again with more --runs` : '';

  if (!worse.length) return `no path slower${better ? ` (${better} better)` : ''}${hidden}`;

  return `slower: ${worse
    .map(
      (r) =>
        `${r.example} ${r.metric.name} ${format(r.diff, r.metric.digits, true)}${r.metric.unit ? ` ${r.metric.unit}` : ''} beyond noise (${format(r.noise, r.metric.digits)})`,
    )
    .join(', ')}${hidden}`;
};

/** The builds that spoil a measure, never measured through. The scripts that take the machine's measuring lock (`perf`,
 * `profile`, `bench`, `feature-colors`…) are not among them: while this one holds it, they only wait for it */
export const BUILDS = ['rustc ', 'wasm-opt', 'scripts/build', 'vitepress build', 'cargo bench'];
/** Games and game streaming: the GPU and the cores taken, whatever the load average says (a game may hold it low) */
export const GAMES = [
  'World of Warcraft',
  'Wow.app',
  'Wow.exe',
  'steamapps/common/',
  'GeForceNOW',
  'Hearthstone',
  'Diablo',
  'StarCraft',
];

/**
 * A game's CPU share (`ps`'s %CPU, a core is 100) under which it sits idle: a launcher or a streaming app left open
 * (GeForce NOW's container idles at 0 % for days) spoils nothing, a game played takes tens of percent
 */
export const IDLE_GAME_CPU = 5;

/**
 * A shell given its commands as text (`zsh -c '…'`): the text may name a build that waits for its turn or is over, and
 * a build that runs has its own process
 */
const SHELL_TEXT = /^(\S*\/)?(zsh|bash|sh) -c /;

/**
 * The processes of a `ps -axo pid=,pcpu=,command=` output matching each list, this process, the shells' texts and idle
 * games left out
 */
export const busyProcesses = (ps: string, self: number): { builds: string[]; games: string[] } => {
  const processes = ps
    .split('\n')
    .map((line) => /^\s*(\d+)\s+([\d.]+)\s+(.*)$/.exec(line))
    .flatMap((m) =>
      m && Number(m[1]) !== self && !m[3]?.includes('against-main') && !SHELL_TEXT.test(m[3] ?? '')
        ? [{ cpu: Number(m[2]), command: m[3] ?? '' }]
        : [],
    );
  const matching = (needles: string[], minCpu: number) =>
    processes.filter((p) => p.cpu >= minCpu && needles.some((n) => p.command.includes(n))).map((p) => p.command);

  return { builds: matching(BUILDS, 0), games: matching(GAMES, IDLE_GAME_CPU) };
};

/**
 * The 1-minute load average over which the machine is busy: its performance cores (Apple's P cores, else half its
 * logical cores, at least 2). A measure keeps about four threads busy (Chrome's renderer, its GPU process, the
 * engine's workers, the driver); an idle Mac sits at 1 to 3. Past its fast cores' count, what else runs pushes the
 * measure's threads onto efficiency cores or makes them wait, and the frames say so.
 */
const maxLoad = async (): Promise<number> => {
  const performance = await $`sysctl -n hw.perflevel0.physicalcpu`.nothrow().quiet().text();

  return Number(performance) || Math.max(2, Math.floor(cpus().length / 2));
};

/** `--max-load` as a number, undefined when not given, NaN when it is not one over 0: no load would ever be over it */
export const loadThreshold = (option: string | undefined): number | undefined => {
  if (option === undefined) return undefined;

  const load = Number(option);

  return load > 0 ? load : Number.NaN;
};

/** The charge (percent) under which a laptop off its charger is not measured. macOS offers its low power mode at 20 % */
const LOW_BATTERY = 30;

/**
 * Whether `pmset -g batt` says the machine runs on a battery nearly empty: it can halve the frame rate from one run to
 * the next (seen at 10 %: 60, then 30 frames per second, on main as on the branch), which reads as a slower branch.
 * On a charged battery the measure goes on, both sides' runs alternating on the same machine. No answer (Linux, a Mac
 * without a battery) is not a battery.
 */
export const lowBattery = (pmset: string): boolean => {
  const charge = /(\d+)%/.exec(pmset)?.[1];

  return pmset.includes("drawing from 'Battery Power'") && charge !== undefined && Number(charge) < LOW_BATTERY;
};

const CACHE = join(tmpdir(), 'isard-perf');
const MAIN = join(CACHE, 'main');
const STAMP = join(CACHE, 'main.built');

/** The constant one-core load of the runs (see `holdClock`), killed on every way out */
let spinner: ReturnType<typeof Bun.spawn> | undefined;

/**
 * One core kept busy by `yes` writing to /dev/null, from the first measured run to the end. An idle Apple Silicon
 * clocks down, so a branch that removes background work reads more main-thread ms/frame than main for the same compiled
 * code; with the same load on both sides the clock holds. `yes` is in neither `BUILDS` nor `GAMES`. The busy check
 * that reads the load average runs before it starts (only "Before building" has a load limit), so it never counts it.
 */
const holdClock = () => {
  spinner = Bun.spawn(['yes'], { stdout: 'ignore', stderr: 'ignore', stdin: 'ignore' });
};

process.on('exit', () => {
  spinner?.kill();
});

const fail = (message: string): never => {
  console.error(`\n${message}`);
  process.exit(1);
};

/**
 * Builds and games running now, and the power: a build always stops, a game, the battery or a load over `load` unless
 * forced (`games` false: building only, what a game or the battery does not spoil)
 */
const checkQuiet = async (
  when: string,
  { load, games: watched, force }: { load: number | undefined; games: boolean; force: boolean },
) => {
  const ps = await $`ps -axo pid=,pcpu=,command=`.quiet().text();
  const { builds, games } = busyProcesses(ps, process.pid);
  const short = (c: string) => (c.length > 100 ? `${c.slice(0, 100)}…` : c);
  const listed = (processes: string[]) => processes.map((c) => `\n    ${short(c)}`).join('');
  const now = loadavg()[0] ?? 0;
  const power = watched ? await $`pmset -g batt`.nothrow().quiet().text() : '';
  const building = builds.length ? [`a build runs (never forced):${listed(builds)}`] : [];
  const busy = [
    ...(watched && games.length ? [`a game runs (the GPU and the cores taken):${listed(games)}`] : []),
    ...(lowBattery(power)
      ? [`the battery is under ${LOW_BATTERY} % (plug it in: a low one halves the frame rate)`]
      : []),
    ...(load !== undefined && now > load
      ? [`the 1-minute load average is ${now.toFixed(1)}, over ${load} (the performance cores)`]
      : []),
  ];
  const reasons = `\n- ${[...building, ...busy].join('\n- ')}`;

  if (!building.length && !busy.length) return;
  if (force && !building.length) {
    console.warn(`\n!!! ${when}: the machine is busy, measured anyway (--force): the numbers are suspect${reasons}\n`);
    return;
  }
  fail(
    `!!! ${when}: the machine is busy, nothing measured, the numbers would be void${reasons}\nMeasure on a quiet machine${building.length ? ' once it is done' : ' (or --force, the numbers then suspect)'}.`,
  );
};

/** A command run to its end in `cwd`, its output shown as it comes; it stops everything when it fails */
const step = async (command: string[], cwd: string, env: Record<string, string> = {}) => {
  console.log(`\n$ ${command.join(' ')}   (${cwd})`);

  const child = Bun.spawn(command, { cwd, env: { ...process.env, ...env }, stdout: 'inherit', stderr: 'inherit' });

  if ((await child.exited) !== 0) fail(`Failed: ${command.join(' ')} in ${cwd}`);
};

/** A measure run in `cwd`, its output shown and kept */
const measure = async (command: string[], cwd: string): Promise<string> => {
  console.log(`\n$ ${command.join(' ')}   (${cwd})`);

  // The environment given: it names the lock's holder (`measure-lock.ts`)
  const child = Bun.spawn(command, { cwd, env: process.env, stdout: 'pipe', stderr: 'pipe' });
  const collect = async (stream: ReadableStream<Uint8Array>, out: NodeJS.WriteStream) => {
    const decoder = new TextDecoder();
    const chunks: string[] = [];

    for await (const chunk of stream) {
      out.write(chunk);
      chunks.push(decoder.decode(chunk, { stream: true }));
    }

    return chunks.join('');
  };
  const [stdout, stderr] = await Promise.all([
    collect(child.stdout, process.stdout),
    collect(child.stderr, process.stderr),
  ]);

  if ((await child.exited) !== 0) fail(`Failed: ${command.join(' ')} in ${cwd}`);

  return stdout + stderr;
};

/** Main's worktree at origin/main (or `base`), built unless the same commit already is (as a profile build or not) */
const prepareMain = async (root: string, kind: string, base = 'origin/main') => {
  await step(['git', 'fetch', 'origin', 'main'], root);

  const commit = (await $`git -C ${root} rev-parse ${base}`.text()).trim();
  const wanted = `${commit} ${kind}`;

  mkdirSync(CACHE, { recursive: true });
  // Another repository around it, or none, would answer git in its place: only a worktree of its own is reused, since
  // what it holds is thrown away below
  const top = await $`git -C ${MAIN} rev-parse --show-toplevel`.nothrow().quiet();

  if (existsSync(MAIN) && top.stdout.toString().trim() !== join(realpathSync(CACHE), basename(MAIN))) {
    rmSync(MAIN, { recursive: true, force: true });
  }
  if (!existsSync(MAIN)) {
    // A worktree deleted with the temporary folder is still registered: forgotten first
    await step(['git', 'worktree', 'prune'], root);
    await step(['git', 'worktree', 'add', '--detach', MAIN, commit], root);
    // A new worktree has no build, whatever the stamp left from the one deleted says
    rmSync(STAMP, { force: true });
  } else {
    await step(['git', 'checkout', '--detach', '--force', commit], MAIN);
  }

  const built = existsSync(STAMP) ? readFileSync(STAMP, 'utf8').trim() : '';

  if (built === wanted) {
    console.log(`\nmain ${commit.slice(0, 10)} already built (${kind}) in ${MAIN}`);
  } else {
    rmSync(STAMP, { force: true });
    // The files generated for another commit are not in git, so the checkout leaves them: one of a class this commit
    // does not have, or in a folder it no longer ignores, would fail its typecheck. The build generates this commit's
    // own
    await step(['git', 'clean', '-fdx', '--', 'packages/typescript/src'], MAIN);
    await step(['bun', 'install', '--frozen-lockfile'], MAIN);
    await step(['bun', 'run', 'build'], MAIN, {
      CARGO_TARGET_DIR: join(MAIN, 'target'),
      ...(kind === 'profile' ? { PROFILE: '1' } : {}),
    });
    writeFileSync(STAMP, wanted);
  }

  return commit;
};

const main = async () => {
  const args = readArgs();
  const root = join(import.meta.dir, '../..');
  const runs = Number(args.option('runs') ?? 2);
  const examples = args.named.length ? args.named : PERF_EXAMPLES;
  const profile = args.has('profile');
  const force = args.has('force');
  const buildOnly = args.has('build-only');
  const passed = args.all.filter((a) => a === '--headed' || a === '--uncapped' || a.startsWith('--angle='));
  const kind = profile ? 'profile' : 'release';
  const givenLoad = loadThreshold(args.option('max-load'));
  const load = buildOnly ? undefined : (givenLoad ?? (await maxLoad()));

  if (givenLoad !== undefined && Number.isNaN(givenLoad))
    fail(`--max-load=${args.option('max-load')}: a number over 0`);
  if (!Number.isInteger(runs) || runs < 1) fail(`--runs=${args.option('runs')}: a whole number, 1 or more`);

  await takeMeasureLock();
  await checkQuiet('Before building', { load, games: !buildOnly, force });

  const branch = (await $`git -C ${root} rev-parse --abbrev-ref HEAD`.text()).trim();
  const head = (await $`git -C ${root} rev-parse HEAD`.text()).trim();
  const dirty = (await $`git -C ${root} status --porcelain`.text()).trim() !== '';
  const commit = await prepareMain(root, kind, args.option('base'));

  if (args.has('no-build')) {
    if (profile) console.log('\n--profile with --no-build: the checkout must have been built with PROFILE=1');
  } else {
    if (profile) console.log('\n--profile: the checkout built with PROFILE=1 too (the engines keep their names)');
    await step(['bun', 'run', 'build'], root, profile ? { PROFILE: '1' } : {});
  }
  if (buildOnly) return;
  if (head === commit) console.log('\nThe checkout is main itself: the table shows the noise alone');

  const sides = { branch: root, main: MAIN };
  const withoutPaths = (text: string): string =>
    text.replaceAll(sides.branch, '<branch>').replaceAll(sides.main, '<main>').replaceAll(homedir(), '~');
  const outputs: { run: number; side: keyof typeof sides; command: string; output: string }[] = [];
  const order = (run: number): (keyof typeof sides)[] => (run % 2 ? ['branch', 'main'] : ['main', 'branch']);
  // The checkout's scripts measure both sides (`--root`: main's build served), so that the same tool measures both
  const commands = (side: keyof typeof sides) => [
    ['bun', 'run', 'perf', ...examples, ...passed, `--root=${sides[side]}`],
    ...(profile ? [['bun', 'run', 'profile', ...examples, '--parts', ...passed, `--root=${sides[side]}`]] : []),
  ];
  const plan = Array.from({ length: runs }, (_, i) => i + 1).flatMap((run) =>
    order(run).flatMap((side) => commands(side).map((command) => ({ run, side, command }))),
  );

  // One after the other, the machine checked before each; one core held busy meanwhile, the same on both sides
  console.log('\nThe runs are taken with a constant one-core load, to hold the CPU clock');
  holdClock();
  await plan.reduce(async (previous, { run, side, command }) => {
    await previous;
    // The load not checked again: the previous measure holds it up
    await checkQuiet(`Run ${run}, ${side}`, { load: undefined, games: true, force });
    console.log(`\n── run ${run}/${runs}: ${side}`);
    outputs.push({ run, side, command: command.join(' '), output: await measure(command, root) });
  }, Promise.resolve());

  spinner?.kill();
  spinner = undefined;

  const samples = (side: keyof typeof sides) =>
    outputs
      .filter((o) => o.side === side)
      .flatMap((o) => (o.command.includes(' profile ') ? parseProfile(o.output) : parsePerf(o.output)));
  const rows = compareAll(samples('main'), samples('branch'));
  const verdict = conclusion(rows);
  // An example new on the branch has no number on main; one the branch no longer measures, or no number at all, fails
  const unread = outputs.filter(
    (o) => (o.command.includes(' profile ') ? parseProfile : parsePerf)(o.output).length === 0,
  );

  if (!rows.length || unread.length || lost(rows, 'branch').length) process.exitCode = 1;
  const stamp = new Date().toISOString().slice(0, 16).replace(/[T:]/g, '-');
  const report = join(CACHE, 'reports', `${stamp}-${branch.replace(/[^\w.-]/g, '-')}.md`);
  const machine = `${cpus()[0]?.model ?? 'unknown CPU'}, ${cpus().length} cores, load ${loadavg()[0]?.toFixed(1)} at the end`;

  console.log(`\n${textTable(rows)}\n\n${verdict}\n`);
  unread.forEach((o) => {
    console.error(`run ${o.run}, ${o.side}: no number read from the output of ${o.command}`);
  });
  mkdirSync(join(CACHE, 'reports'), { recursive: true });
  writeFileSync(
    report,
    [
      `# ${branch} against main`,
      '',
      `- branch: \`${branch}\` ${head.slice(0, 10)}${dirty ? ' (uncommitted changes)' : ''}`,
      `- main: ${commit.slice(0, 10)}`,
      `- ${runs} run${runs > 1 ? 's' : ''} a side, alternated${profile ? '; PROFILE=1 builds' : ''}${force ? '; forced on a busy machine' : ''}`,
      `- ${machine}`,
      '- runs taken with a constant one-core load, to hold the CPU clock (the same on both sides)',
      '',
      markdownTable(rows),
      '',
      `**${verdict}**`,
      '',
      '## Aligned',
      '',
      '```text',
      textTable(rows),
      '```',
      '',
      '## Raw outputs',
      // Posted on the pull request: the two checkouts by their names, not their paths on this machine
      ...outputs.flatMap((o) => [
        '',
        `### Run ${o.run}, ${o.side}: \`${withoutPaths(o.command)}\``,
        '',
        '```text',
        withoutPaths(o.output.trimEnd()),
        '```',
      ]),
      '',
    ].join('\n'),
  );
  console.log(`Report (Markdown table for the PR, raw outputs): ${report}`);
};

if (import.meta.main) await main();
