/**
 * A target: one binding of the public API (the TypeScript facade, React, the web component, Python, React Native, the
 * references), written from the patterns of the model. Each one is a file of `targets/`, its own templates inside:
 * adding a target or teaching one a pattern touches no other.
 */
import type { Model } from './patterns.ts';

/** What a target writes: a whole file, or the region of a file between its markers (`// <api:name>` … `// </api:name>`,
 * `#` in Python), formatted as the lint has it */
export interface Output {
  path: string;
  region?: string;
  text: string;
  format: 'biome' | 'ruff';
}

export interface Target {
  name: string;
  outputs(model: Model): Output[];
  /** A command run once the outputs are written (a file made from them by its own script), `--check` given to it in a
   * check; undefined when it cannot run (its inputs not built) */
  command?(check: boolean): { run: string[]; skipped?: string } | undefined;
}
