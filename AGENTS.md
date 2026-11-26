# Code assistants working on isard

The rules of the repository are the same for people and for code assistants: read `CONTRIBUTING.md` and
`docs/contribute/domain.md` first.

## Skills and agents

The procedures of the repository are in `.agents/`, in plain Markdown that any tool can read:

- `.agents/skills/<name>/SKILL.md`: one procedure each (the Agent Skills format: a front matter with `name` and
  `description`, the description saying when to use it). Before a task, read the skills whose description matches it:
  where code goes (`place-the-code`), how a class is shaped (`class-review`), each code gesture (`add-a-setter`,
  `add-a-wasm-export`, `report-an-error`…), porting to the target architecture (`port-to-the-target`),
  checks before a merge (`before-merge`).
- `.agents/agents/<name>.md`: reviewers with a narrow task (structure, geodesy, performance, an independent review of
  generated code). A tool without sub-agents can follow one as a checklist.

Skills, agents, code and identifiers are in English.

## Setup, once per clone

```sh
bun run setup:agents
```

A tool that looks for its skills in a folder of its own gets a symbolic link from that folder to `.agents/skills` and
`.agents/agents` (never a copy: two copies would diverge; a junction on Windows). Run again, it changes nothing. A
folder already there (the copy of an older checkout) is moved aside to `<name>.old`, never deleted. The tools' own
folders stay out of git; the list of them is `TOOL_FOLDERS` in `scripts/dev/agents-links.ts`.

## Commits

No mention of a code assistant in commits, pull requests or code comments: no "Generated with" line, no
`Co-Authored-By` trailer for a tool.
