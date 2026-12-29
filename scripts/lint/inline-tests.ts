/**
 * Rust unit tests inline, as Rust has them: at the end of the module they test, in `#[cfg(test)] mod tests { use
 * super::*; … }`, never in a file of their own under `src/` (docs/contribute/domain.md, rule 6). Integration and
 * acceptance tests stay in each crate's `tests/`.
 *
 *   bun scripts/lint/inline-tests.ts           moves every test module declared `mod tests;` (or `mod <x>_tests;`) in a
 *                                         crate's `src/` back into the module, at its end, removes the folders left
 *                                         empty, then runs `cargo fmt`; run again, it finds nothing left to move
 *   bun scripts/lint/inline-tests.ts --check   lists the test modules in a file of their own and fails if there is one
 *                                         (`bun run lint`)
 *
 * A test module in a file is a `mod tests;` or `mod <x>_tests;` declaration, or a `tests.rs` or `<x>_tests.rs` file,
 * under a crate's `src/`. Moved, its attributes and its visibility stay on `mod … {`, its `//!` doc becomes the `///`
 * doc above them, its body is indented by one level (the lines inside a multi-line literal aside), and the paths of
 * `include_bytes!` and the like are made relative to the module's file.
 */
import { existsSync, readdirSync, readFileSync, rmdirSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve } from 'node:path';

type LexState =
  | { kind: 'code' }
  | { kind: 'block'; depth: number }
  | { kind: 'string' }
  | { kind: 'raw'; hashes: number };

/** A line of a file as the lexer leaves it: in a literal or a comment where it starts, the braces' depth there */
type Line = { text: string; inLiteral: boolean; depth: number };

/** A test module declared in a file: its lines from its first attribute or doc to the declaration */
type Declaration = { name: string; visibility: string; start: number; line: number; attributes: string[] };

const CODE: LexState = { kind: 'code' };
const INDENT = '    ';
const DECLARATION = /^((?:pub(?:\([^)]*\))?\s+)?)mod (tests|\w+_tests);\s*$/;
const MODULE_DECLARATION = /^(?:pub(?:\([^)]*\))?\s+)?mod \w+;/;
const TEST_FILE = /(^|_)tests\.rs$/;
const RAW_STRING = /^[bc]?r(#*)"/;
const CHAR_LITERAL = /^'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'])'/u;
const INCLUDE = /(include(?:_str|_bytes)?!\(\s*")([^"]+)"/g;
/** Crate roots whose `mod x;` is looked for beside them, as a `mod.rs`'s */
const DIRECTORY_OWNERS = new Set(['lib.rs', 'main.rs', 'mod.rs']);

const isIdentifier = (c: string | undefined) => c !== undefined && /\w/.test(c);

/** The lexer over a line from the state the previous one left: the state at its end and its braces' balance */
const lexLine = (text: string, from: LexState) => {
  let state = from;
  let braces = 0;
  let i = 0;

  while (i < text.length) {
    const rest = text.slice(i);

    if (state.kind === 'block') {
      if (rest.startsWith('*/')) {
        state = state.depth === 1 ? CODE : { kind: 'block', depth: state.depth - 1 };
        i += 2;
      } else if (rest.startsWith('/*')) {
        state = { kind: 'block', depth: state.depth + 1 };
        i += 2;
      } else i++;
    } else if (state.kind === 'string') {
      if (text[i] === '\\') i += 2;
      else {
        if (text[i] === '"') state = CODE;
        i++;
      }
    } else if (state.kind === 'raw') {
      if (rest.startsWith(`"${'#'.repeat(state.hashes)}`)) {
        i += 1 + state.hashes;
        state = CODE;
      } else i++;
    } else {
      if (rest.startsWith('//')) break;

      const raw = isIdentifier(text[i - 1]) ? null : RAW_STRING.exec(rest);
      const char = text[i] === "'" ? CHAR_LITERAL.exec(rest) : null;

      if (rest.startsWith('/*')) {
        state = { kind: 'block', depth: 1 };
        i += 2;
      } else if (raw) {
        state = { kind: 'raw', hashes: raw[1]?.length ?? 0 };
        i += raw[0].length;
      } else if (text[i] === '"') {
        state = { kind: 'string' };
        i++;
      } else if (char) i += char[0].length;
      else {
        if (text[i] === '{') braces++;
        if (text[i] === '}') braces--;
        i++;
      }
    }
  }

  return { state, braces };
};

/** The lines of a file, each with where the lexer stands at its start */
const lex = (source: string): Line[] => {
  let state: LexState = CODE;
  let depth = 0;

  return source.split('\n').map((text) => {
    const line = { text, inLiteral: state.kind !== 'code', depth };
    const after = lexLine(text, state);

    state = after.state;
    depth += after.braces;

    return line;
  });
};

/** The test modules a file declares in files of their own, at its top level */
const declarations = (lines: Line[]): Declaration[] =>
  lines.flatMap((line, index) => {
    const match = line.inLiteral || line.depth !== 0 ? null : DECLARATION.exec(line.text);

    if (!match) return [];

    let start = index;

    while (/^(#\[|\/\/\/)/.test(lines[start - 1]?.text ?? '')) start--;

    const attributes = lines.slice(start, index).map(({ text }) => text);

    return [{ name: match[2] ?? '', visibility: match[1] ?? '', start, line: index, attributes }];
  });

/** Where a declared module's file is */
const fileOf = (file: string, name: string) =>
  DIRECTORY_OWNERS.has(basename(file))
    ? join(dirname(file), `${name}.rs`)
    : join(dirname(file), basename(file, '.rs'), `${name}.rs`);

/** A module's file as an inline module of `file`: its doc above, its body indented, its includes' paths fixed */
const inline = (file: string, declaration: Declaration, target: string) => {
  const lines = lex(readFileSync(target, 'utf8').replace(/\n+$/, ''));
  const doc = lines.findIndex(({ text }) => !text.startsWith('//!'));
  const docs = lines.slice(0, doc).map(({ text }) => text.replace(/^\/\/!/, '///'));
  const body = lines.slice(doc).map(({ text, inLiteral }) => {
    if (inLiteral) return text;

    const fixed = text.replace(
      INCLUDE,
      (_, call, path) => `${call}${relative(dirname(file), resolve(dirname(target), path))}"`,
    );

    return fixed.trim() === '' ? '' : `${INDENT}${fixed}`;
  });

  while (body.length && body[0]?.trim() === '') body.shift();

  if (lines.some(({ text, inLiteral, depth }) => !inLiteral && depth === 0 && MODULE_DECLARATION.test(text))) {
    throw new Error(`${target}: declares modules of its own, to move by hand`);
  }

  const outer = declaration.attributes.filter((text) => text.startsWith('///'));
  const attributes = declaration.attributes.filter((text) => !text.startsWith('///'));

  return [...outer, ...docs, ...attributes, `${declaration.visibility}mod ${declaration.name} {`, ...body, '}'];
};

/** Where the crates are: the architecture's, the WebAssembly modules' and the applications' */
const RUST_SOURCES = ['crates/*.rs', 'bindings/*.rs', 'apps/*.rs'];

// The files are named from the repository's root, wherever the script is run from
process.chdir(join(import.meta.dir, '../..'));

const rustFiles = () => {
  const listed = Bun.spawnSync(['git', 'ls-files', '-co', '--exclude-standard', ...RUST_SOURCES]);

  if (!listed.success) throw new Error(`git ls-files: ${new TextDecoder().decode(listed.stderr)}`);

  return (
    new TextDecoder()
      .decode(listed.stdout)
      .split('\n')
      // A crate of a level of `crates/` (`crates/domain/map`), a WebAssembly module's (`bindings/`) or an application's
      .filter((file) => /^(crates\/([^/]+\/)?|bindings\/|apps\/)[^/]+\/src\//.test(file) && existsSync(file))
      .sort()
  );
};

const files = rustFiles();

if (files.length === 0) throw new Error('no Rust source found: nothing checked');

const found = files.flatMap((file) => {
  const lines = lex(readFileSync(file, 'utf8'));
  const declared = declarations(lines);

  return declared.length ? [{ file, lines, declared }] : [];
});

if (process.argv.includes('--check')) {
  const declared = found.flatMap(({ file, declared }) =>
    declared.map(({ name, line }) => `${file}:${line + 1}: \`mod ${name};\`, its tests in a file of their own`),
  );
  const apart = files.filter((file) => TEST_FILE.test(basename(file))).map((file) => `${file}: a test file in src/`);
  const problems = [...declared, ...apart];

  if (problems.length) {
    console.error(problems.join('\n'));
    console.error(
      '\nRust unit tests go inline, at the end of the module they test (docs/contribute/domain.md, rule 6): ' +
        '`#[cfg(test)] mod tests { use super::*; … }`. `bun scripts/lint/inline-tests.ts` moves them.',
    );
    process.exit(1);
  }
  console.log(`inline tests: ${files.length} Rust sources keep their unit tests in them`);
  process.exit(0);
}

// Every module read before anything is written: a run stopped on a module to move by hand changes nothing
const moves = found.map(({ file, lines, declared }) => {
  const blocks = declared.map((declaration) => {
    const target = fileOf(file, declaration.name);

    if (!existsSync(target)) throw new Error(`${file}: mod ${declaration.name}, its file ${target} not found`);

    return { target, block: inline(file, declaration, target) };
  });
  const removed = new Set(
    declared.flatMap(({ start, line }) => Array.from({ length: line - start + 1 }, (_, i) => start + i)),
  );
  const kept = lines.filter((_, index) => !removed.has(index)).map(({ text }) => text);
  const text = `${[kept.join('\n').replace(/\n+$/, ''), ...blocks.map(({ block }) => block.join('\n'))].join('\n\n')}\n`;

  return { file, text, targets: blocks.map(({ target }) => target) };
});

moves.forEach(({ file, text, targets }) => {
  writeFileSync(file, text);
  targets.forEach((target) => {
    rmSync(target);
    console.log(`${target} -> ${file}`);

    const directory = dirname(target);

    if (readdirSync(directory).length === 0) rmdirSync(directory);
  });
});

if (moves.length) {
  const fmt = Bun.spawnSync(['cargo', 'fmt', '--all'], { stdout: 'inherit', stderr: 'inherit' });

  if (!fmt.success) process.exit(1);
}

console.log(
  `${moves.reduce((sum, { targets }) => sum + targets.length, 0)} test modules moved into ${moves.length} files`,
);
