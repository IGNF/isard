# A pull request

A change reaches `main` through a pull request whose checks pass, reviewed before it is merged. It goes this way.

## 1. An issue first, for a change of behaviour

A change of the API or of what the map does starts with an issue, discussed before the code. A fix or a small
improvement can go straight to a pull request.

## 2. A branch

```sh
git switch main && git pull
git switch -c circles-blur      # a short name saying what it does
```

## 3. The change, with what comes with it

- **Its tests**: Rust in the crate (`cargo test -p <crate>`), TypeScript in `packages/typescript/test/` (`bun test`
  and the test file).
- **When it shows on a map**: an example in its five versions, its visual test, its picture ([Visual
  tests](./visual-tests)).
- **Its docs**: the page of the guide or of the layer, `docs/api.md` for a new method.
- **Its line in `CHANGELOG.md`**, under `[Unreleased]`.
- **Its cost**: a change of the drawing, the workers or the data path measured before and after (`bun run perf:main`, see
  [Performance](../guide/performance)).

## 4. Commits

Messages in English, saying what changed as a sentence: "Circles blurred at their edge (`blur`)". Format before
committing (`bun run format`).

## 5. The checks, locally

```sh
bun run check --visual
```

The same steps as GitHub's checks, in the same order; the table at the end says what failed.

## 6. The pull request

```sh
git push -u origin circles-blur
gh pr create
```

Its template asks what the change does and why (`Closes #…`), and lists the points of
[CONTRIBUTING.md](https://github.com/IGNF/isard/blob/main/CONTRIBUTING.md#before-merging-into-main) it is reviewed
against: performance, no technical debt, readable, in the repository's conventions, no duplication, fits the design.

On GitHub, the checks run on it: the build, lint, types and tests, then the visual tests on five runners. A failure
names its step; the visual tests attach their pictures to the run.

## 7. Review and merge

A reviewer reads it against the same points. What falls short is fixed in the pull request, not left for later. Once
approved and green, it is merged into `main`, and the docs site is deployed.
