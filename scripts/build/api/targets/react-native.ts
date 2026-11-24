/**
 * The files made from the bindings by their own scripts, run once the bindings are written: React Native's names of
 * isard's methods (`packages/react-native/src/methods.ts`, from the built declarations: skipped when they are not
 * built, `bun run test`'s check covers it), the Python reference (`docs/python/reference.md`, from the docstrings).
 * The TypeScript reference is TypeDoc's, from the declarations, at the site's build
 */
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import type { Target } from 'wasm-facade';

const root = join(import.meta.dir, '../../../..');

export const reactNative: Target = {
  name: 'react-native',
  outputs: () => [],
  command: (_context, check) => {
    const run = ['bun', 'packages/react-native/scripts/build-page.ts', ...(check ? ['--check'] : [])];

    return existsSync(join(root, 'packages/typescript/dist'))
      ? { run }
      : { run, skipped: 'packages/typescript/dist not built (`bun run build`): checked by `bun run test`' };
  },
};

export default reactNative;
