/**
 * Rust tests in their own file: a module's tests are declared `#[cfg(test)] mod tests;` in it and written in
 * `<module>/tests.rs` (`tests.rs` beside a `lib.rs`, `main.rs` or `mod.rs`), not inline at the end of the source.
 *
 *   bun scripts/split-tests.ts           moves every inline test module of the repository's Rust (vendor/ aside) to its
 *                                        file, then runs `cargo fmt`; run again, it finds nothing left to move
 *   bun scripts/split-tests.ts --check   lists the inline test modules left and fails if there is one (`bun run lint`)
 *
 * A test module is an inline `mod <name> { … }` whose `#[cfg(…)]` holds `test` (outside a `not(…)`), or any inline
 * `mod tests { … }`. Its outer attributes stay on the declaration (`#[cfg(test)]`, an `#[allow(…)]`), its `///` doc
 * becomes the `//!` doc of the new file, its body is unindented by one level; the paths of `include_bytes!` and the
 * like are made relative to the new file. A binary's root (`src/bin/x.rs`) declares it with a `#[path]` to
 * `src/bin/x/<name>.rs`, where Cargo does not take it for another binary.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';

type LexState =
  | { kind: 'code' }
  | { kind: 'block'; depth: number }
  | { kind: 'string' }
  | { kind: 'raw'; hashes: number };

/** A line of a file as the lexer leaves it: in a literal or a comment where it starts, the braces' depth there */
type Line = { text: string; inLiteral: boolean; depth: number };

/** An inline module of tests found in a file: its lines from its first attribute or doc to its closing brace */
type TestModule = {
  name: string;
  /** The line of its first attribute, doc or comment */
  start: number;
  /** The line of `mod <name> {` */
  header: number;
  /** The line of its closing brace */
  end: number;
  /** Nested in another item: left to move by hand */
  nested: boolean;
};

const CODE: LexState = { kind: 'code' };
const INDENT = '    ';
const MODULE_HEADER = /^(\s*)(?:pub(?:\([^)]*\))?\s+)?mod (\w+)\s*\{\s*$/;
const MODULE_DECLARATION = /^(?:pub(?:\([^)]*\))?\s+)?mod \w+;$/;
const RAW_STRING = /^[bc]?r(#*)"/;
const CHAR_LITERAL = /^'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'])'/u;
const INCLUDE = /(include(?:_str|_bytes)?!\(\s*")([^"/][^"]*)"/g;
/** Crate roots whose `mod x;` is looked for beside them, as a `mod.rs`'s */
const DIRECTORY_OWNERS = new Set(['lib.rs', 'main.rs', 'mod.rs']);
/** Binaries, examples, benches and integration tests: each `*.rs` of these directories is a crate root of its own */
const TARGET_ROOT = /(^|\/)(src\/bin|examples|benches|tests)\/[^/]+\.rs$/;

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

/** Whether a `#[cfg(…)]` holds `test` where it counts: `not(test)` is the code of the other builds */
const cfgHoldsTest = (attribute: string) => {
  const cfg = /^#\[cfg\((.*)\)\]$/.exec(attribute.trim())?.[1];

  if (cfg === undefined) return false;

  let positive = cfg;

  while (/not\([^()]*\)/.test(positive)) positive = positive.replace(/not\([^()]*\)/g, '');

  return /\btest\b/.test(positive);
};

/** The inline test modules of a file */
const testModules = (lines: Line[]): TestModule[] =>
  lines.flatMap((line, header) => {
    const match = line.inLiteral ? null : MODULE_HEADER.exec(line.text);

    if (!match) return [];

    const [, indent = '', name = ''] = match;
    const isPrefix = (above: Line | undefined) =>
      above !== undefined && !above.inLiteral && /^(#\[|\/\/)/.test(above.text.slice(indent.length));
    let start = header;

    while (isPrefix(lines[start - 1])) start--;

    const prefix = lines.slice(start, header).map(({ text }) => text.trim());

    if (name !== 'tests' && !prefix.some(cfgHoldsTest)) return [];
    if (prefix.some((text) => text.startsWith('#[') && !text.endsWith(']'))) {
      throw new Error(`mod ${name} at line ${header + 1}: an attribute over several lines, to move by hand`);
    }

    const end = lines.findIndex(
      (l, i) => i > header && !l.inLiteral && l.depth === line.depth + 1 && l.text.trim() === '}',
    );

    if (end < 0) throw new Error(`mod ${name} at line ${header + 1}: its closing brace not found`);

    return [{ name, start, header, end, nested: indent !== '' || line.depth !== 0 }];
  });

/** Where a module's file goes, and the `#[path]` its declaration needs when `mod x;` would not find it there */
const placement = (file: string, name: string) => {
  const directory = dirname(file);
  const stem = basename(file, '.rs');

  if (DIRECTORY_OWNERS.has(basename(file))) return { target: join(directory, `${name}.rs`), path: null, depth: 0 };
  if (TARGET_ROOT.test(file)) {
    return { target: join(directory, stem, `${name}.rs`), path: `${stem}/${name}.rs`, depth: 1 };
  }

  return { target: join(directory, stem, `${name}.rs`), path: null, depth: 1 };
};

/** The new file of a module: its doc as the file's, its body one level less indented, its includes' paths fixed */
const moduleFile = (lines: Line[], module: TestModule, depth: number) => {
  const prefix = lines.slice(module.start, module.header).map(({ text }) => text);
  const doc = prefix.filter((text) => text.startsWith('///')).map((text) => text.replace(/^\/\/\//, '//!'));
  const comments = prefix.filter((text) => text.startsWith('//') && !text.startsWith('///'));
  const body = lines.slice(module.header + 1, module.end).map(({ text, inLiteral }) => {
    if (inLiteral) return text;

    const unindented = text.startsWith(INDENT) ? text.slice(INDENT.length) : text.trimStart();

    return unindented.replace(INCLUDE, (_, call, path) => `${call}${'../'.repeat(depth)}${path}"`);
  });
  const head = [...doc, ...comments];

  while (body.length && body[0]?.trim() === '') body.shift();
  while (body.length && body.at(-1)?.trim() === '') body.pop();

  return `${[...head, ...(head.length ? [''] : []), ...body].join('\n')}\n`;
};

/** The file with its test modules taken out and declared, alongside the declarations of its other modules if it has */
const declared = (lines: Line[], modules: TestModule[], declarations: string[]) => {
  const texts = lines.map(({ text }) => text);

  // From the last, so that the lines of the first stay where they are: where it was is where the declarations go
  const removedAt = [...modules].reverse().map(({ start, end }) => {
    const blankAround = texts[start - 1]?.trim() === '' && (texts[end + 1] ?? '').trim() === '';
    const from = blankAround ? start - 1 : start;

    texts.splice(from, end - from + 1);

    return from;
  });

  const kept = lex(texts.join('\n'));
  const group = kept.findIndex(
    ({ text, inLiteral, depth }) => !inLiteral && depth === 0 && MODULE_DECLARATION.test(text),
  );

  if (group >= 0) {
    let last = group;

    while (/^(#\[|\/\/\/|(pub(\([^)]*\))?\s+)?mod \w+;$)/.test(kept[last + 1]?.text ?? '')) last++;
    while (!MODULE_DECLARATION.test(kept[last]?.text ?? '')) last--;
    texts.splice(last + 1, 0, ...declarations);
  } else {
    // Blank lines around, doubled ones left to `cargo fmt`
    texts.splice(Math.min(removedAt.at(-1) ?? texts.length, texts.length), 0, '', ...declarations, '');
  }

  return `${texts.join('\n').replace(/\n+$/, '')}\n`;
};

const rustFiles = () =>
  new TextDecoder()
    .decode(Bun.spawnSync(['git', 'ls-files', '-co', '--exclude-standard', '*.rs']).stdout)
    .split('\n')
    .filter((file) => file && !file.startsWith('vendor/') && existsSync(file))
    .sort();

const found = rustFiles().flatMap((file) => {
  const lines = lex(readFileSync(file, 'utf8'));
  const modules = testModules(lines);

  return modules.length ? [{ file, lines, modules }] : [];
});

if (process.argv.includes('--check')) {
  if (found.length) {
    found.forEach(({ file, modules }) => {
      modules.forEach(({ name, header }) => {
        console.error(`${file}:${header + 1}: inline test module \`mod ${name} {\``);
      });
    });
    console.error(
      '\nRust tests go in their own file (CONTRIBUTING.md, A change): `#[cfg(test)] mod tests;` in the module, the ' +
        'tests in `<module>/tests.rs`. `bun scripts/split-tests.ts` moves them.',
    );
    process.exit(1);
  }

  process.exit(0);
}

const nested = found.flatMap(({ file, modules }) =>
  modules.filter((m) => m.nested).map(({ name, header }) => `${file}:${header + 1}: mod ${name}`),
);

if (nested.length) {
  console.error(`Test modules nested in another item, to move by hand:\n${nested.join('\n')}`);
  process.exit(1);
}

// Every target checked before anything is written: a run stopped by a clash changes nothing
const moves = found.map(({ file, lines, modules }) => ({
  file,
  lines,
  modules,
  files: modules.map((module) => {
    const { target, path, depth } = placement(file, module.name);
    const content = moduleFile(lines, module, depth);

    if (existsSync(target) && readFileSync(target, 'utf8') !== content) {
      throw new Error(`${file}: mod ${module.name} goes to ${target}, which exists already: move it by hand`);
    }

    const attributes = lines
      .slice(module.start, module.header)
      .flatMap(({ text }) => (text.startsWith('#') ? [text] : []));
    const declaration = [...attributes, ...(path ? [`#[path = "${path}"]`] : []), `mod ${module.name};`];

    return { target, content, declaration };
  }),
}));

moves.forEach(({ file, lines, modules, files }) => {
  files.forEach(({ target, content }) => {
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, content);
    console.log(target);
  });
  writeFileSync(
    file,
    declared(
      lines,
      modules,
      files.flatMap(({ declaration }) => declaration),
    ),
  );
});

if (moves.length) {
  const fmt = Bun.spawnSync(['cargo', 'fmt', '--all'], { stdout: 'inherit', stderr: 'inherit' });

  if (!fmt.success) process.exit(1);
}

console.log(`${moves.reduce((sum, { files }) => sum + files.length, 0)} test modules moved from ${moves.length} files`);
