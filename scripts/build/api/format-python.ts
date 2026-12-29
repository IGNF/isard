/**
 * The generated Python, formatted by ruff where uv is (`test:python` checks it there); as written elsewhere (a build
 * without the Python tools: nothing there reads its format). wasm-facade gives the file's text on stdin, takes it back
 * on stdout
 */

import { spawnSync } from 'node:child_process';
import { join } from 'node:path';

const [name = 'generated.py'] = process.argv.slice(2);
const text = await Bun.stdin.text();
const formatted = Bun.which('uv')
  ? spawnSync(
      'uv',
      [
        '--directory',
        join(import.meta.dir, '../../../packages/python'),
        'run',
        'ruff',
        'format',
        '--stdin-filename',
        name,
        '-',
      ],
      { input: text, encoding: 'utf8' },
    )
  : undefined;

// What ruff says of a file it cannot read: the generated Python is wrong
if (formatted && formatted.status !== 0) {
  console.error(`${name} not formatted: ${formatted.stderr}`);
  process.exit(1);
}

process.stdout.write(formatted?.stdout ?? text);
