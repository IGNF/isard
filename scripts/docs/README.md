# Docs: what the site is built with

| Script | Command | What it makes |
| --- | --- | --- |
| `docs.ts` | `bun run docs:site` (and `docs:dev`) | the built examples copied into the site (`docs/public/live`), then the StackBlitz projects and the sandbox's files |
| `stackblitz.ts`, `example-files.ts` | by `docs.ts` | each example as a StackBlitz project, from the files its page reaches |
| `sandbox.ts`, `bricks.ts` | by `docs.ts` | what the site's sandbox runs an example with; the bricks read from the examples' `#region brick` |
| `schema.ts` | by the build and `docs.ts` | the JSON Schema of a map's description |
| `examples-index.ts` | `bun run docs:examples` | the examples' index page and README tables, from the catalog |
| `example-calls.ts` | `bun run docs:calls [examples]` | what each example calls, loads and reaches (`docs/examples/calls.json`), Chrome on the network |
| `thumbs.ts` | `bun run docs:thumbs [examples] [--all]` | the gallery's thumbnails |

Their tests (`*.test.ts`, with `bun test scripts`) check the sandbox, the bricks (each compiles on its own), the
schema against the examples' descriptions and the examples' index. Reading the output: each prints what it wrote, and
fails on what it cannot make.
