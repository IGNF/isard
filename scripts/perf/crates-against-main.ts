/**
 * Measures the crates of the current commit against main: their Criterion benchmarks (`benches/` of each crate), then
 * what the map asks for without a GPU (`isard tiles`, `isard draws`), compared line by line. The Performance workflow
 * runs it on each pull request that touches the Rust (.github/workflows/performance.yml).
 *
 *   bun run perf:crates                    HEAD against the commit it left origin/main at
 *   bun run perf:crates --base=<commit>    against that commit; `--base=HEAD --all` shows the noise alone
 *   bun run perf:crates --runs=3           times each benchmark runs on each side
 *   bun run perf:crates --all              the benchmarks whose program did not change too
 *
 * Only what is committed is measured. Both commits are built one after the other in a worktree of their own, in the
 * temporary folder: at the same path, a benchmark that no change reaches is the same program byte for byte, and is not
 * run. The others run on both sides in turn, so that a machine that slows down slows both.
 *
 * It sees no frame, no GPU and no browser: `bun run perf:main` measures those, on a real machine. A benchmark found
 * slower does not fail the script, whose numbers a shared runner makes: it says what to measure again.
 */
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { $, Glob } from 'bun';
import { readArgs } from '../shared/args.ts';
import { takeMeasureLock } from '../shared/measure-lock.ts';

/** The crates with benchmarks, and the command line whose reports are compared */
const PACKAGES = ['isard-graphic-engine', 'isard-layers', 'isard-map', 'isard-services', 'isard-system', 'isard-tools'];
/** The features their benchmarks need: without them Cargo leaves a benchmark out, or a part of it */
const FEATURES = [
  'isard-graphic-engine/animation',
  'isard-graphic-engine/draco',
  'isard-graphic-engine/ktx2',
  'isard-layers/brotli',
  'isard-layers/instanced',
  'isard-layers/laz',
  'isard-layers/military-symbols',
  'isard-layers/sog',
  'isard-system/native',
];

/**
 * A benchmark's runs: short, the runs of each side in turn count more than one long run. Ten samples are Criterion's
 * least; a benchmark that sets its own number keeps it
 */
const CRITERION = ['--bench', '--sample-size=10', '--warm-up-time=0.2', '--measurement-time=0.4', '--noplot'];

/** The change under which two times are the same, as a share of main's: a shared runner's noise, estimated so far */
export const THRESHOLD = 0.1;

/** The reports of `isard` compared: the tiles a view asks for, the draws and the memory of a small scene */
const REPORTS = [
  ['tiles', '--center', '2.35,48.85', '--zoom', '15'],
  ['tiles', '--center', '2.35,48.85', '--zoom', '15', '--pitch', '60', '--bearing', '30'],
  ['tiles', '--zoom', '3', '--globe'],
  ['draws', '--blocks', '8'],
];

type Side = 'main' | 'branch';

/** A benchmark's time in a run: the median of an iteration, in nanoseconds */
export interface Time {
  side: Side;
  /** Its file and its name in it (`mvt: a tile decoded`) */
  bench: string;
  ns: number;
}

export type Verdict = 'same' | 'faster' | 'SLOWER' | 'only on main' | 'only on the branch';

/** A benchmark on both sides: the fastest run of each, the least disturbed one */
export interface Row {
  bench: string;
  main?: number;
  branch?: number;
  /** The branch's time over main's, minus one */
  change?: number;
  verdict: Verdict;
}

/** Slower or faster when the change is over the threshold and no run of one side reaches those of the other */
const compare = (bench: string, main: number[], branch: number[]): Row => {
  if (!main.length) return { bench, branch: Math.min(...branch), verdict: 'only on the branch' };
  if (!branch.length) return { bench, main: Math.min(...main), verdict: 'only on main' };

  const [m, b] = [Math.min(...main), Math.min(...branch)];
  const change = b / m - 1;
  const row = { bench, main: m, branch: b, change };

  if (change > THRESHOLD && b > Math.max(...main)) return { ...row, verdict: 'SLOWER' };
  if (change < -THRESHOLD && m > Math.max(...branch)) return { ...row, verdict: 'faster' };

  return { ...row, verdict: 'same' };
};

/** Every benchmark timed on either side, in the order first met */
export const compareAll = (times: Time[]): Row[] => {
  const of = (bench: string, side: Side) => times.filter((t) => t.bench === bench && t.side === side).map((t) => t.ns);

  return [...new Set(times.map((t) => t.bench))].map((bench) => compare(bench, of(bench, 'main'), of(bench, 'branch')));
};

const duration = (ns: number | undefined): string => {
  if (ns === undefined) return '–';
  if (ns < 1e3) return `${ns.toFixed(1)} ns`;
  if (ns < 1e6) return `${(ns / 1e3).toFixed(1)} µs`;

  return `${(ns / 1e6).toFixed(2)} ms`;
};

const percent = (change: number | undefined): string =>
  change === undefined ? '–' : `${change > 0 ? '+' : ''}${(change * 100).toFixed(1)} %`;

const table = (rows: Row[]): string =>
  [
    '| benchmark | main | branch | change | verdict |',
    '| --- | ---: | ---: | ---: | --- |',
    ...rows.map(
      (r) =>
        `| ${r.bench.replaceAll('|', '\\|')} | ${duration(r.main)} | ${duration(r.branch)} | ${percent(r.change)} | ${r.verdict} |`,
    ),
  ].join('\n');

/** What was measured, for the report */
export interface Measured {
  rows: Row[];
  /** The benchmark files whose program is the same on both sides, not run */
  unchanged: string[];
  /** The benchmark files that stopped on an error, with their side */
  failed: string[];
  /** The difference of the reports of `isard`, as `git diff` writes it; empty when they are the same */
  reports: string;
}

/** What the times say in one sentence: no verdict on what stopped, or when nothing was timed */
const conclusion = ({ rows, unchanged, failed }: Measured): string => {
  const slower = rows.filter((r) => r.verdict === 'SLOWER').length;
  const threshold = `${THRESHOLD * 100} %`;

  if (slower) {
    return `**${slower} of ${rows.length} benchmarks slower** by more than ${threshold}: to measure again on a quiet machine.`;
  }
  if (!rows.length) return failed.length || !unchanged.length ? '**Nothing was compared.**' : 'No benchmark changed.';

  const timed = `No benchmark slower by more than ${threshold} (${rows.length} run)`;

  return failed.length ? `${timed}, **but some stopped**.` : `${timed}.`;
};

/** The report, in Markdown: what changed first, every time folded under it */
export const markdown = (measured: Measured): string => {
  const { rows, unchanged, failed, reports } = measured;
  const changed = rows.filter((r) => r.verdict !== 'same');

  return [
    '## The crates against main',
    '',
    conclusion(measured),
    ...(unchanged.length ? ['', `Not run, their program the same on both sides: ${unchanged.join(', ')}.`] : []),
    ...(failed.length ? ['', `**Stopped on an error**: ${failed.join(', ')}.`] : []),
    ...(changed.length ? ['', table(changed)] : []),
    ...(rows.length ? ['', '<details><summary>Every time</summary>', '', table(rows), '', '</details>'] : []),
    '',
    '### Tiles, draws and GPU memory',
    '',
    ...(reports
      ? ['What `isard tiles` and `isard draws` print differs:', '', '```diff', reports.trimEnd(), '```']
      : ['`isard tiles` and `isard draws` print the same.']),
    '',
    'Frames, GPU time and loading are not measured here: `bun run perf:main`, on a real machine.',
    '',
  ].join('\n');
};

const WORK = join(tmpdir(), 'isard-perf', 'crates');
const TREE = join(WORK, 'tree');

/** A program built: its name, its copy, the folder Cargo would run it from */
interface Program {
  name: string;
  path: string;
  cwd: string;
}

/** The part read of the line `cargo build` prints, as JSON, for each thing it builds */
interface Artifact {
  reason: string;
  manifest_path?: string;
  target?: { name: string };
  executable?: string | null;
}

/** The benchmarks and `isard` built at `commit`, copied apart: the next build writes over them */
const build = async (side: Side, commit: string): Promise<Program[]> => {
  await $`git checkout --quiet --detach --force ${commit}`.cwd(TREE);

  // Linked without the release's LTO, minutes for each of the programs: both sides are built the same, but a cost that
  // only comes from what LTO inlines between crates is not seen
  const packages = PACKAGES.flatMap((name) => ['-p', name]);
  const output =
    await $`cargo build --profile bench --config profile.bench.lto=false ${packages} --features ${FEATURES.join(',')} --bench ${'*'} --bin isard --message-format json-render-diagnostics`
      .cwd(TREE)
      .text();
  const folder = join(WORK, side);

  // Emptied first: macOS may kill a signed program written over another
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(folder, { recursive: true });

  return output
    .split('\n')
    .filter((line) => line.startsWith('{'))
    .map((line): Artifact => JSON.parse(line))
    .flatMap(({ reason, executable, target, manifest_path: manifest }) => {
      if (reason !== 'compiler-artifact' || !executable || !target || !manifest) return [];

      const path = join(folder, target.name);

      copyFileSync(executable, path);

      return [{ name: target.name, path, cwd: dirname(manifest) }];
    });
};

/** A benchmark file's run: the time of each of its benchmarks; undefined when it stops on an error */
const run = async (side: Side, { name, path, cwd }: Program): Promise<Time[] | undefined> => {
  const results = join(WORK, 'criterion');

  rmSync(results, { recursive: true, force: true });

  const { exitCode, stderr } = await $`${path} ${CRITERION}`
    .cwd(cwd)
    .env({ ...process.env, CRITERION_HOME: results })
    .nothrow()
    .quiet();

  if (exitCode !== 0) {
    console.error(`${name} (${side}) stopped:\n${stderr}`);
    return undefined;
  }

  return [...new Glob('**/new/benchmark.json').scanSync(results)].sort().map((file) => {
    const { full_id: id } = JSON.parse(readFileSync(join(results, file), 'utf8'));
    const estimates = JSON.parse(readFileSync(join(results, dirname(file), 'estimates.json'), 'utf8'));

    return { side, bench: `${name}: ${id}`, ns: estimates.median.point_estimate };
  });
};

/** What `isard` prints for the views and the scene compared, in one file, and the commands that stopped on an error */
const writeReports = async (side: Side, isard: string): Promise<{ file: string; failed: string[] }> => {
  const outputs: string[] = [];
  const failed: string[] = [];

  for (const args of REPORTS) {
    // A command one side does not have prints its error, which the comparison then shows
    const { stdout, stderr, exitCode } = await $`${isard} ${args}`.cwd(TREE).nothrow().quiet();
    const command = `isard ${args.join(' ')}`;

    outputs.push(`$ ${command}\n${stdout}${stderr}`);
    if (exitCode !== 0) failed.push(`${command} (${side})`);
  }

  const file = join(WORK, `${side}.txt`);

  await Bun.write(file, outputs.join('\n'));

  return { file, failed };
};

const programNamed = (programs: Program[], name: string): Program | undefined => programs.find((p) => p.name === name);

const main = async () => {
  const args = readArgs();
  const root = join(import.meta.dir, '../..');
  const runs = Number(args.option('runs') ?? 3);

  if (!Number.isInteger(runs) || runs < 1) {
    console.error(`--runs=${args.option('runs')}: a whole number, 1 or more`);
    process.exit(1);
  }

  const branch = (await $`git -C ${root} rev-parse HEAD`.text()).trim();
  const base = args.option('base');
  const commit = (
    base
      ? await $`git -C ${root} rev-parse --verify ${`${base}^{commit}`}`.text()
      : await $`git -C ${root} merge-base HEAD origin/main`.text()
  ).trim();

  await takeMeasureLock();

  // A worktree deleted with the temporary folder is still registered: forgotten first
  await $`git -C ${root} worktree prune`;
  if (!existsSync(TREE)) await $`git -C ${root} worktree add --quiet --detach ${TREE} ${commit}`;

  const before = await build('main', commit);
  const after = await build('branch', branch);
  const benches = [...new Set([...before, ...after].map((p) => p.name))].filter((name) => name !== 'isard');
  const same = (name: string) => {
    const [a, b] = [programNamed(before, name), programNamed(after, name)];

    return !args.has('all') && !!a && !!b && readFileSync(a.path).equals(readFileSync(b.path));
  };
  const unchanged = benches.filter(same);
  const measured = benches.filter((name) => !unchanged.includes(name));
  const times: Time[] = [];
  const failed = new Set<string>();

  for (let turn = 0; turn < runs; turn++) {
    // The first of the two changes at each turn: what a first run costs is not always the same side's
    const sides: Side[] = turn % 2 ? ['branch', 'main'] : ['main', 'branch'];

    for (const name of measured) {
      for (const side of sides) {
        const program = programNamed(side === 'main' ? before : after, name);

        if (!program) continue;
        console.log(`run ${turn + 1}/${runs}: ${name} (${side})`);

        const timed = await run(side, program);

        if (timed) times.push(...timed);
        else failed.add(`${name} (${side})`);
      }
    }
  }

  const [mainIsard, branchIsard] = [programNamed(before, 'isard'), programNamed(after, 'isard')];

  if (!mainIsard || !branchIsard) throw new Error('`isard` not among the programs built');

  const printed = [await writeReports('main', mainIsard.path), await writeReports('branch', branchIsard.path)];

  printed
    .flatMap((side) => side.failed)
    .forEach((command) => {
      failed.add(command);
    });

  // Exits 1 when the files differ
  const reports = await $`git diff --no-index --no-color ${printed.map(({ file }) => basename(file))}`
    .cwd(WORK)
    .nothrow()
    .quiet()
    .text();
  const rows = compareAll(times);
  const report = markdown({ rows, unchanged, failed: [...failed], reports });
  const summary = process.env.GITHUB_STEP_SUMMARY;

  console.log(`\n${report}`);
  // Nothing timed though something had to be: no comparison to rely on
  if (!rows.length && measured.length) process.exitCode = 1;
  if (!summary) return;
  appendFileSync(summary, report);

  // Shown on the pull request's checks, which the job's summary is not
  const slower = rows.filter((r) => r.verdict === 'SLOWER').map((r) => `${r.bench} ${percent(r.change)}`);

  if (slower.length) console.log(`::warning title=Benchmarks slower than main::${slower.join(', ')}`);
  if (failed.size) console.log(`::warning title=Not compared, stopped on an error::${[...failed].join(', ')}`);
  if (reports) console.log('::warning title=Tiles, draws or GPU memory differ from main::see the summary of the job');
};

if (import.meta.main) await main();
