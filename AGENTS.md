# Code assistants working on isard

The rules of the repository are the same for people and for code assistants: read `CONTRIBUTING.md` and
`docs/contribute/domain.md` first.

## Skills and agents

The procedures of the repository are in `.agents/`, in plain Markdown that any tool can read:

- `.agents/skills/<name>/SKILL.md`: one procedure each (the Agent Skills format: a front matter with `name` and
  `description`, the description saying when to use it). Before a task, read the skills whose description matches it:
  where code goes (`placer-le-code`), how a class is shaped (`revue-classes`), each code gesture (`ajouter-un-setter`,
  `ajouter-un-export-wasm`, `signaler-une-erreur`…), porting to the target architecture (`porter-vers-la-cible`),
  checks before a merge (`avant-merge`).
- `.agents/agents/<name>.md`: reviewers with a narrow task (structure, geodesy, performance, an independent review of
  generated code). A tool without sub-agents can follow one as a checklist.

The skills are written in French, the code and its identifiers in English.

A tool that looks for its skills in a folder of its own points to these by a symbolic link from that folder (never a
copy: two copies would diverge). Each tool's own folder stays out of git.

## Commits

No mention of a code assistant in commits, pull requests or code comments: no "Generated with" line, no
`Co-Authored-By` trailer for a tool.
