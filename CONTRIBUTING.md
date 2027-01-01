# Contributing

Thank you for helping. New to the repository: read
[A first change](https://ignf.github.io/isard/contribute/) first. It says what isard is made of, how to
build it, and follows one change to the screen. This page takes a change from a branch to `main`.

## 1. An issue first, for a change of behaviour

A change of the API or of what the map does starts with an issue, discussed before the code. A fix or a small improvement
can go straight to a pull request.

## 2. A branch

```sh
git switch main && git pull
git switch -c circles-blur      # a short name saying what it does
```

A member of the IGNF organization pushes the branch to `origin`; anyone else, to a fork.

## 3. The change, with what comes with it

- **The code, in the folder of its trade.** A trade imports another only as `scripts/lint/trades.json` declares; a new
  dependency is added there and said in the pull request
  ([the rules](https://ignf.github.io/isard/contribute/domain#the-rules)). Code and comments are in
  English. Every public Rust item is documented, every `unsafe` justified.
- **Its tests.** Rust unit tests are at the end of the file they test, a crate's integration tests in its `tests/`, the
  TypeScript tests in `packages/typescript/test/<trade>/`, the Python ones in `packages/python/tests/`.
- **Its docs**: the page of the guide or of the layer, `docs/api.md` for a new method.
- **An example**, when a new feature shows on a map
  ([its versions](https://ignf.github.io/isard/guide/develop#the-examples-four-versions)).
- **Its line in `CHANGELOG.md`**, under `[Unreleased]`, when a user can see the change.

Commit messages are in English and say what changed as a sentence: "Circles blurred at their edge (`blur`)". Format before
committing: `bun run format`.

## 4. The checks

```sh
bun run check             # what GitHub's checks run, but for the browser's tests, then a table of what passed
bun run check --visual    # and the examples drawn in a headless browser, compared with their pictures
bun run check lint test   # only these steps
bun run perf:main         # the heavy examples on main and on the branch: a before/after table
```

Three steps run on GitHub only: the fuzz targets compiled, the dependencies' licences and vulnerabilities, the bill of
materials.

`bun run perf:main` is for a change of the drawing, the workers or the data path. It needs a quiet machine: it refuses to
run beside a build or another measure ([Performance](https://ignf.github.io/isard/guide/performance)).
`bun run perf:crates` compares the crates' benchmarks with main's; the Performance workflow runs it on each pull request
that touches the Rust and writes the table in its summary.

The build fails when a WebAssembly module, the package or a worker grows past its size budget
(`scripts/build/modules.ts` for a module, `scripts/build/size.ts` for the rest). Raise the budget only on purpose, with
a line saying why.

## 5. The pull request

```sh
git push -u origin circles-blur
gh pr create
```

The checks run on it. A failure names its step; the visual tests attach their pictures to the run. Once approved and
green, the pull request is merged into `main`, and the documentation site is deployed.

## Before merging into `main`

Green checks are not enough. Each pull request is reviewed against these points, and what falls short is fixed in the
pull request, not left for later.

- **Performance.** The change does not make frame times, the main thread, loading or memory worse, measured before and
  after. A cost in bytes may be accepted on purpose, a cost in time may not.
- **No technical debt.** No workaround, `TODO`, dead code or temporary file. What the change found broken nearby is fixed
  or written down in an issue.
- **Readable.** A developer new to the code understands it: names that say what things are, functions with one purpose,
  comments that say why.
- **In the repository's conventions.** It reads like the code around it (`biome.json`, `rustfmt.toml`, the workspace
  lints).
- **No duplication.** It reuses what exists, and shares what it repeats.
- **It fits.** There is no second way of doing what the code already does, and the public API stays consistent.

## Releases

Raising the version and merging it to `main` is the release: how, in
[Develop and release](https://ignf.github.io/isard/guide/develop#release).
