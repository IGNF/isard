# Code assistants working on isard

The rules of the repository are the same for people and for code assistants. Read `docs/contribute/index.md` (a first
change) and `CONTRIBUTING.md` first. Before adding or moving a file, a crate or a dependency, read the rules of
`docs/contribute/domain.md`; before questioning the architecture, `docs/contribute/decisions.md`.

## Skills and agents

The procedures of the repository are in `.agents/`, in plain Markdown that any tool can read:

- `.agents/skills/<name>/SKILL.md`: one procedure each (the Agent Skills format: a front matter with `name` and
  `description`, the description saying when to use it). Before a task, read the skills whose description matches it:
  where code goes (`place-the-code`), how a class is shaped (`class-review`), each code gesture (`add-a-setter`,
  `add-a-wasm-export`, `report-an-error`…), an existing implementation replaced or moved (`replace-an-implementation`),
  checks before a merge (`before-merge`).
- `.agents/agents/<name>.md`: reviewers with a narrow task (structure, geodesy, performance, an independent review of
  generated code). A tool without sub-agents can follow one as a checklist.

Skills, agents, code and identifiers are in English.

## Setup, once per clone

```sh
bun run setup:agents
```

A tool that looks for its skills in a folder of its own gets a symbolic link from that folder to `.agents/skills` and
`.agents/agents` (never a copy: two copies would diverge; a junction on Windows). Today one tool is linked: Claude
Code, whose folder is `.claude` (its `skills` and `agents` become links). Tools that read `AGENTS.md` and `.agents`
directly (Codex and others) need nothing. Another tool with a folder of its own is added to `TOOL_FOLDERS` in
`scripts/dev/agents-links.ts`, and its folder to `.gitignore`. Run again, the command changes nothing. A folder
already there (the copy of an older checkout) is moved aside to `<name>.old` (`<name>.old.1`, `.old.2`… when that one
is taken), never deleted. The tools' own folders stay out of git.

## Commits

No mention of a code assistant in commits, pull requests or code comments: no "Generated with" line, no
`Co-Authored-By` trailer for a tool.
