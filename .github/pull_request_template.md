## What and why

<!-- What the change does, and why; the issue it closes (Closes #…) -->

## Checks

- [ ] `bun run build`, `lint`, `typecheck`, `test` and `docs:check` pass (and `test:visual` for a change of rendering)
- [ ] Tests, docs and, when it shows on a map, an example for a new feature
- [ ] An entry in `CHANGELOG.md` under `[Unreleased]`

## Before merging (see CONTRIBUTING.md)

- [ ] Performance measured before and after (`bun run perf:main`), no worse without a reason given here; sizes within budget
- [ ] No technical debt left: no workaround, `TODO`, dead code or temporary file; what was found broken is fixed
- [ ] Readable by a developer new to the code, clean, in the repository's conventions
- [ ] No duplication: existing code reused, repeated code shared
- [ ] Fits the design around it and the rest of the API
