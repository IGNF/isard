# Visual tests

Each example is drawn in a headless Chrome, on the CPU, from recorded data, and its picture compared with the one in
the repository. A change that moves pixels shows here, before it is merged.

## How they work

- `bun run test:visual` opens each built example (`bun run build` first) at 640 × 400, through the WebGL2 fallback on
  SwiftShader: the same picture on every machine with the same Chrome ([Setup](./setup#chrome-for-the-visual-tests)).
- Every request is answered from `tests/visual/fixtures` (recorded once from the real URLs): no network, the same tiles
  each time. A request without a recording is answered 404 and reported, without failing.
- The map's canvas is compared with `tests/visual/baseline/<example>.png` (pixelmatch): more than 0.5 % of pixels
  differing fails.
- Each example's Python, React Native and web component versions are drawn too and compared with the TypeScript
  version's picture: `<example>.python`, `<example>.react-native`, `<example>.element`. A change made in one version
  only fails, naming the version that drifted.

## Running them

```sh
bun run test:visual                 # every example: some minutes
bun run test:visual basic globe     # these only (and their views and versions)
bun run test:visual --jobs=4        # four browsers at once (default: 3 locally, 1 in CI and when recording)
bun run check --visual              # with all the other checks
```

`--jobs` draws several examples at once, each in its own headless Chrome. SwiftShader draws on the CPU: past the
machine's cores, pages only wait longer, the pictures stay the same. The CI runs one per runner, on five runners
(`--shard=i/5`).

## Reading the output

One line per example as it ends, in the order they end:

```text
[3/8] ✓ basic.react-native                  0.15 %   2.7 s    10 req 1.1 MB
[5/8] ✗ globe                               2.31 %   3.0 s    19 req 0.2 MB  2.31 % of the pixels differ (at most 0.50 %)
```

Its mark (`✓` alike, `✗` failed, `✎` baseline written, `·` version drawn without comparing, `–` left out), its name,
the share of its pixels apart from the baseline, the time it took to be done, the requests answered from the fixtures,
then why it failed, or a warning in parentheses.

A summary follows: how many were alike, the failures and their reasons, where their pictures are, the command to
rewrite their baselines if the change was meant, the warnings that do not fail (requests without fixture, page errors,
a page not done in time: they may explain a difference) and the slowest examples. The exit code is 1 when one failed.

## Reading a failure

A failing example leaves three pictures in `tests/visual/out/` (not committed): `<name>.png` what was drawn,
`<name>.baseline.png` the baseline it was compared with, and `<name>.diff.png` their difference, the differing pixels in
red. An example with no baseline yet leaves only `<name>.png`. In the checks, the same folder is attached to the failed run
(`visual-diffs-<n>`, in the run's artifacts on GitHub).

Then decide:

- **The change was not meant to move these pixels**: it is a regression, fix the code.
- **It was**: update the baseline, look at the new picture, and commit it with the change.

## Updating a picture

```sh
bun run test:visual basic --update    # rewrite basic's baseline from what it draws now
git diff --stat tests/visual/baseline # the pictures changed: open each one before committing
```

A new example needs its data recorded once:

```sh
bun run test:visual my-example --record   # fetch what is not recorded yet, store it as fixtures, write the baseline
```

Named, `--record` only adds the requests not recorded yet. Without a name it records every example and removes the
fixtures no example asks for any more: the whole set rewritten, for the rare time it is meant.

## On both renderers

The visual tests draw through the WebGL2 fallback only. A change of the drawing is also looked at through WebGPU:

```sh
bun run port basic globe       # each example drawn through WebGPU, then the fallback (port-*.png at the root)
```
