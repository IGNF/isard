# Tests beyond the unit tests

| Script | Command | What it does |
| --- | --- | --- |
| `visual.ts`, `visual/` | `bun run test:visual [names] [--update] [--record] [--shard=i/n] [--jobs=N]` | the visual tests on Playwright Test (`playwright.config.ts` at the root): each example drawn in headless Chrome from recorded fixtures, compared with its baseline |
| `port.ts` | `bun run port <examples> [--renderer=webgpu\|webgl2]` | each example drawn through WebGPU and through the WebGL2 fallback, a screenshot of each (`port-*.png` at the root) and its page's errors |
| `check.ts` | `bun run check [steps] [--visual]` | the CI's checks in their order, each run whatever the last gave |

Reading the output:

- `test:visual`: Playwright's line per case (✓ or ✘), then a summary: the failures and why, the folder of their
  pictures (`tests/visual/out/`), the `--update` command, the warnings that do not fail, and the HTML report to open
  (`bunx playwright show-report tests/visual/report`). See [docs/contribute/visual-tests.md](../../docs/contribute/visual-tests.md).
- `port`: a line per example and renderer (its screenshot, `drawn through …` when the map took another renderer, its
  errors), then a summary. Not a test: it exits 0, the pictures are to be looked at.
- `check`: each step's own output under `── <step>`, then a line per step (`✓`, `✗`, `–` left out) and the commands
  to run the failed ones again.
