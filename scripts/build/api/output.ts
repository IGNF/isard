/** The targets' outputs put in their files: the regions spliced, each file formatted, then written or compared */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';
import type { Output } from './target.ts';

/** `text` between the marker lines of region `name` (kept), the rest of `file` as it is */
export const region = (file: string, name: string, text: string, comment: '//' | '#'): string => {
  const open = `${comment} <api:${name}>`;
  const close = `${comment} </api:${name}>`;
  const start = file.indexOf(open);
  const end = file.indexOf(close);

  if (start < 0 || end < start) throw new Error(`api: no region ${open} … ${close}`);

  const head = file.slice(0, file.indexOf('\n', start) + 1);
  const tail = file.slice(file.lastIndexOf('\n', end));

  return `${head}${text}${tail}`;
};

const formatted = async (root: string, path: string, text: string, format: Output['format']): Promise<string> => {
  const input = new Response(text);
  const name = path.split('/').at(-1) ?? path;
  const out =
    format === 'biome'
      ? await $`bunx biome format --stdin-file-path=${name} < ${input}`.cwd(root).quiet()
      : await $`uv --directory packages/python run ruff format --stdin-filename ${name} - < ${input}`.cwd(root).quiet();

  return out.text();
};

/** Each file the outputs make, formatted: the paths whose file differs (written unless `check`) */
export const apply = async (root: string, outputs: Output[], check: boolean): Promise<string[]> => {
  const paths = [...new Set(outputs.map((o) => o.path))];
  const stale: string[] = [];

  for (const path of paths) {
    const own = outputs.filter((o) => o.path === path);
    const full = join(root, path);
    const current = readFileSync(full, { encoding: 'utf8', flag: 'a+' });
    const comment = path.endsWith('.py') ? '#' : '//';
    const whole = own.find((o) => o.region === undefined);
    const text = whole ? whole.text : own.reduce((file, o) => region(file, o.region ?? '', o.text, comment), current);
    const result = await formatted(root, path, text, own[0]?.format ?? 'biome');

    if (result === current) continue;
    stale.push(path);
    if (!check) writeFileSync(full, result);
  }

  return stale;
};
