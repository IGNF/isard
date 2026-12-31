# Release

| Script | Command | What it does |
| --- | --- | --- |
| `release-prepare.ts` | `bun run release:prepare <version>` | the two packages (npm, Python) at one version, the changelog's `[Unreleased]` made the version's section, then `release:dry` |
| `release.ts` | `bun run release:dry`; `--publish` by the Release workflow (`.github/workflows/release.yml`) | checks a release (version, changelog, build, lint, types, tests) and packs it; on main, publishes what npm does not have, tags it, attaches the bill of materials |
| `release-state.ts` | used by `release.ts` and the Release workflow | what is left of a release: all of it, its GitHub release or some of its files (a run that failed half way, run again on the same commit), nothing |
| `cli-packages.ts` | used by `release.ts` | the command line's binary for each platform as its own npm package (`isard-cli-<os>-<cpu>`), isard's optional dependencies |
| `changelog-merge.ts` | git's merge driver, set up by `bun run setup:git` | `CHANGELOG.md` merged by entries, so branches merged one after the other do not conflict |
| `version-section.ts` | used by `release-prepare.ts` | the changelog's `[Unreleased]` made the version's section |

Reading the output: `release:dry` says each step and, at the end, the file list each new version would publish;
a step that fails stops it with its reason.
