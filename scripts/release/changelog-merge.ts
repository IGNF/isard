/**
 * Git's merge driver for `CHANGELOG.md`: branches merged one after the other all add entries to `[Unreleased]`, and a
 * text merge conflicts on each. The result is our file plus the entries their side added since the base, each in its
 * section (Added, Changed, Fixed…), and without the entries their side removed or rewrote. Anything else their side
 * changed outside `[Unreleased]` falls back to git's own text merge.
 *
 * Set up once per clone (`bun run setup:git`): `.gitattributes` names the driver, this configures it.
 *   git config merge.changelog.driver 'bun scripts/release/changelog-merge.ts %O %A %B'
 */
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';

/** An entry: its section's heading and its text, from its `- ` to the line before the next entry or heading */
export type Entry = { section: string; text: string };

const heading = '## [Unreleased]';

/** Where `[Unreleased]` starts and ends (the next release's heading, or the end) */
const unreleased = (file: string): [number, number] => {
  const start = file.indexOf(heading);

  if (start < 0) throw new Error(`no "${heading}" section`);

  const next = file.indexOf('\n## [', start + heading.length);

  return [start, next < 0 ? file.length : next + 1];
};

/** The entries of `[Unreleased]`, in order */
export const entries = (file: string): Entry[] => {
  const [start, end] = unreleased(file);
  const blocks = file.slice(start, end).split(/^(?=### |- )/m);
  const sections = blocks.map(
    (_, i) =>
      blocks
        .slice(0, i + 1)
        .reverse()
        .find((block) => block.startsWith('### '))
        ?.split('\n', 1)[0] ?? '',
  );

  return blocks.flatMap((block, i) =>
    block.startsWith('- ') ? [{ section: sections[i] ?? '', text: block.trimEnd() }] : [],
  );
};

/** Everything but `[Unreleased]`'s body */
const outside = (file: string): string => {
  const [start, end] = unreleased(file);

  return file.slice(0, start) + file.slice(end);
};

/** Our `[Unreleased]` without one entry, the space after it too */
const without = (body: string, text: string): string => {
  const at = body.indexOf(text);

  return at < 0 ? body : body.slice(0, at) + body.slice(at + text.length).replace(/^\s*\n(?=\S)/, '');
};

/** Our `[Unreleased]` with one more entry at the end of its section (made if missing), spaced as that section is */
const added = (body: string, entry: Entry): string => {
  const at = body.indexOf(`${entry.section}\n`);

  if (at < 0) return `${body.trimEnd()}\n\n${entry.section}\n\n${entry.text}\n\n`;

  const next = body.slice(at + entry.section.length).search(/^### /m);
  const end = next < 0 ? body.length : at + entry.section.length + next;
  const part = body.slice(at, end).trimEnd();
  // A section whose entries follow each other without a blank line stays so
  const gap = /[^\n]\n- /.test(part.slice(entry.section.length)) ? '\n' : '\n\n';

  return `${body.slice(0, at)}${part}${gap}${entry.text}\n\n${body.slice(end).replace(/^\s+/, '')}`;
};

/** Ours, plus what theirs added since the base, minus what theirs removed; undefined when theirs changed more */
export const merge = (base: string, ours: string, theirs: string): string | undefined => {
  if (outside(theirs) !== outside(base)) return undefined;

  const before = new Set(entries(base).map((entry) => entry.text));
  const after = new Set(entries(theirs).map((entry) => entry.text));
  const mine = new Set(entries(ours).map((entry) => entry.text));
  const [start, end] = unreleased(ours);
  const removed = [...before]
    .filter((text) => !after.has(text) && mine.has(text))
    .reduce(without, ours.slice(start, end));
  const body = entries(theirs)
    .filter((entry) => !before.has(entry.text) && !mine.has(entry.text))
    .reduce(added, removed);

  return ours.slice(0, start) + body + ours.slice(end);
};

if (import.meta.main) {
  const [basePath, oursPath, theirsPath] = process.argv.slice(2);

  if (!basePath || !oursPath || !theirsPath) throw new Error('usage: changelog-merge.ts <base> <ours> <theirs>');

  const merged = merge(
    readFileSync(basePath, 'utf8'),
    readFileSync(oursPath, 'utf8'),
    readFileSync(theirsPath, 'utf8'),
  );

  if (merged === undefined) {
    const text = spawnSync('git', ['merge-file', oursPath, basePath, theirsPath], { stdio: 'inherit' });

    process.exit(text.status ?? 1);
  }

  writeFileSync(oursPath, merged);
}
