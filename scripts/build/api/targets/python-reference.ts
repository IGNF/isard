/**
 * The files made from the bindings by their own scripts, run once the bindings are written: React Native's names of
 * isard's methods (`packages/react-native/src/methods.ts`, from the built declarations: skipped when they are not
 * built, `bun run test`'s check covers it), the Python reference (`docs/python/reference.md`, from the docstrings).
 * The TypeScript reference is TypeDoc's, from the declarations, at the site's build
 */
import type { Target } from 'wasm-facade';

export const pythonReference: Target = {
  name: 'python-reference',
  outputs: () => [],
  command: (_context, check) => ({
    ...(Bun.which('uv') ? {} : { skipped: 'uv not found: made by `bun run test:python`' }),
    run: [
      'uv',
      '--directory',
      'packages/python',
      'run',
      'python',
      'scripts/reference.py',
      ...(check ? ['--check'] : []),
    ],
  }),
};

export default pythonReference;
