# Visual tests

Each example is drawn in a headless Chrome, on the CPU, from recorded data, and its picture compared with the one in
the repository. A change that moves pixels shows here, before it is merged.

## How they work

- They are [Playwright Test](https://playwright.dev/docs/intro) tests: a test per example, view and version
  (`scripts/test/visual/visual.playwright.ts`, configured by `playwright.config.ts` at the root).
- Each built example (`bun run build` first) is opened at 640 × 400 in a headless Chrome, drawn by SwiftShader on
  the CPU: the same picture on every machine with the same Chrome ([Setup](./setup#chrome-for-the-visual-tests)).
- Every request, the page's and its workers', is answered from `tests/visual/fixtures` (recorded once from the real
  URLs): no network, the same tiles each time. A request without a recording is answered 404 and reported, without
  failing: how many tiles past the screen's edge a map asks for depends on timing, only the pixels decide.
- The test waits until the map is done (no request, no worker job and no frame for a while), then compares the map's
  canvas with `tests/visual/baseline/<example>.png` (pixelmatch): more than 0.5 % of pixels differing fails. An
  example on a closed network also fails if it reaches another origin than it allows.
- Chrome plays Safari 26, the oldest browser supported, on one point: it refuses a WebGPU limit Safari 26 does not know
  (`scripts/test/visual/safari-limits.ts`), for a refused device is no map at all.
- Each example's Python and web component versions are drawn too and compared with the TypeScript version's
  picture: `<example>.python`, `<example>.element`. A change made in one version
  only fails, naming the version that drifted. The Python versions' states are made once before the tests, with
  [uv](https://docs.astral.sh/uv/); without it they are skipped.

What is drawn and how each case is opened (its viewport, a frozen clock, a view, the opt-in examples, too heavy for
the repository's fixtures) is in `scripts/test/visual/cases.ts`.

## Running them

```sh
bun run test:visual                 # every example: some minutes
bun run test:visual basic globe     # these only (and their views and versions)
bun run test:visual --jobs=4        # four browsers at once (default: 3 locally, 1 in CI and when recording)
bun run check --visual              # with all the other checks
```

`--jobs` draws several examples at once, each in its own headless Chrome (a Playwright worker). SwiftShader draws on
the CPU: past the machine's cores, pages only wait longer, the pictures stay the same. The CI runs one per runner, on
five runners (`bunx --bun playwright test --shard=i/5`). `bun run test:visual` passes any other `--` flag to
Playwright (`--list`, `--reporter=line`…); the tests need Bun's runtime, hence `bunx --bun` when Playwright is run
directly.

## Reading the output

Playwright's line per case as it ends, then a summary:

```text
  ✓  5 scripts/test/visual/visual.playwright.ts:126:3 › globe (3.5s)
  ✘  2 scripts/test/visual/visual.playwright.ts:126:3 › basic (4.2s)

Visual tests: 7 alike, 1 failed, 0 skipped, in 12 s
  ✗ basic: 2.31 % of the pixels differ from basic.png (at most 0.50 %)
      pictures: tests/visual/out/visual.playwright.ts-basic/ (-expected, -actual, -diff: red, the pixels apart)
  meant to change? bun run test:visual basic --update
  ! vector: 2 requests without fixture, answered 404 (https://…)
  the report: bunx playwright show-report tests/visual/report
```

The warnings (`!`) do not fail: requests without fixture, which may explain a difference. An error of the page and a
page not done in time fail the case, whatever its picture. The exit code is 1 when a case failed.

## The report

Each local run writes an HTML report into `tests/visual/report/` (not committed):

```sh
bunx playwright show-report tests/visual/report
```

Each case shows its steps (the page opened, the wait until the map is done), its annotations (the requests and
megabytes answered from the fixtures, the share of pixels apart, the warnings) and, when it failed, its pictures as an
image diff: the difference, the picture drawn, the baseline, side by side, or a slider between them.

In the checks, the five runners' reports are merged into one, `visual-report` in the run's artifacts on GitHub:
download and unzip it, then `bunx playwright show-report <its folder>`.

## Reading a failure

A failing case leaves three pictures in its folder of `tests/visual/out/` (not committed):
`<name>-actual.png` what was drawn, `<name>-expected.png` the baseline it was compared with, and `<name>-diff.png`
their difference, the differing pixels in red. A case with no baseline yet leaves only `<name>-actual.png`. In the
checks, the same folder is attached to the failed runner (`visual-diffs-<n>`, in the run's artifacts).

Then decide:

- **The change was not meant to move these pixels**: it is a regression, fix the code.
- **It was**: update the baseline, look at the new picture, and commit it with the change.

## Updating a picture

```sh
bun run test:visual basic --update    # rewrite basic's baseline from what it draws now
git diff --stat tests/visual/baseline # the pictures changed: open each one before committing
```

Only `--update` (or `--record`) writes a baseline; Playwright's own `--update-snapshots` does nothing here. A version
(`basic.python`…) never writes its example's baseline: it is drawn and compared with it.

A new example needs its data recorded once:

```sh
bun run test:visual my-example --record   # fetch what is not recorded yet, store it as fixtures, write the baseline
```

A recording runs one browser: the servers recorded from limit requests, and the fixtures' manifest is written once,
at the end. Named, `--record` only adds the requests not recorded yet. Without a name it records every example and removes the
fixtures no example asks for any more: the whole set rewritten, for the rare time it is meant.

## On the GPU

The visual tests draw on the CPU. A change of the drawing is also looked at on the machine's GPU, against `main`:

```sh
bun run port basic globe       # each example drawn through WebGPU (port-*.png at the root), to compare with main's
```
