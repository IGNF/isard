/**
 * The quick build, `bun run dev`'s (`build.ts --quick`): only the modules whose code changed, without wasm-opt. It is
 * for looking at, neither to ship nor to measure. The file below says that the modules' bindings hold one: written
 * before the first module, taken away by a whole `bun run build` that ends. While it is there the size check, the
 * release, the documentation's site and the measures refuse to run (`refuseQuickBuild`).
 */
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const MARK = join(import.meta.dir, '../../packages/typescript/src/generated/wasm/quick-build.json');

/** The hash of each module's `.wasm` as Cargo made it, when it was last bound: one the same is not bound again */
export type Bound = Record<string, string>;

/** The modules a quick build bound; none after a whole build, whose own are bound again */
export const readBound = (): Bound => (existsSync(MARK) ? JSON.parse(readFileSync(MARK, 'utf8')) : {});

export const writeBound = (bound: Bound): void => {
  writeFileSync(MARK, JSON.stringify(bound));
};

/** Whether the last build is a quick one, or did not end */
export const hasQuickBuild = (): boolean => existsSync(MARK);

/** The bindings are a whole build's again */
export const forgetQuickBuild = (): void => {
  rmSync(MARK, { force: true });
};

/** Stops a script that ships or measures what is built, when it is a quick build or one that did not end */
export const refuseQuickBuild = (): void => {
  if (!hasQuickBuild()) return;

  console.error('The last build is a quick one (`bun run dev`) or did not end: run `bun run build` first');
  process.exit(1);
};
