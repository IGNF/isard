/**
 * Links the folders where code assistants look for their skills and agents to the repository's own, `.agents/skills`
 * and `.agents/agents` (AGENTS.md): one set of files, never a copy that would diverge. Run once per clone
 * (`bun run setup:agents`); run again, it changes nothing.
 *
 * A folder already there that is not the link (the copy an older checkout had, from when they were versioned in it) is
 * moved aside, `<name>.old` (`<name>.old.1`, `.old.2`… when that one is taken too), never deleted: its path is printed,
 * to be checked and removed by hand.
 */
import { lstatSync, mkdirSync, readlinkSync, renameSync, symlinkSync } from 'node:fs';
import { join, relative } from 'node:path';

const root = join(import.meta.dir, '../..');
/** The tools' own folders, each linked to the repository's skills and agents (each one also in `.gitignore`) */
const TOOL_FOLDERS = ['.claude'];
const KINDS = ['skills', 'agents'];

/** Whether something is at `path`: a file, a folder or a link, a broken one too (lstat, not exists) */
const taken = (path: string): boolean => lstatSync(path, { throwIfNoEntry: false }) !== undefined;

/** The first free name to move `at` aside to: `<at>.old`, then `<at>.old.1`, `<at>.old.2`… */
const asideName = (at: string): string => {
  if (!taken(`${at}.old`)) return `${at}.old`;

  let n = 1;

  while (taken(`${at}.old.${n}`)) n += 1;

  return `${at}.old.${n}`;
};

const link = (folder: string, kind: string): string => {
  const at = join(root, folder, kind);
  const target = relative(join(root, folder), join(root, '.agents', kind));

  mkdirSync(join(root, folder), { recursive: true });

  // A broken link too (lstat, not exists)
  const stat = lstatSync(at, { throwIfNoEntry: false });

  if (stat?.isSymbolicLink() && readlinkSync(at) === target) return `${folder}/${kind}: already linked`;

  const aside = stat ? asideName(at) : undefined;

  if (aside) renameSync(at, aside);
  // A junction on Windows: a directory link without the developer mode
  symlinkSync(process.platform === 'win32' ? join(root, '.agents', kind) : target, at, 'junction');

  return aside
    ? `${folder}/${kind}: linked to .agents/${kind}; the folder there before moved to ${relative(root, aside)}`
    : `${folder}/${kind}: linked to .agents/${kind}`;
};

TOOL_FOLDERS.flatMap((folder) => KINDS.map((kind) => link(folder, kind))).forEach((line) => {
  console.log(line);
});
