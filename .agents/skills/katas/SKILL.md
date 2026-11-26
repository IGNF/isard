---
name: katas
description: Keeps the isard workshop's katas up to date — the kata/* branches (one commit on main: the failing tests or the test to write) rebuilt on the current main after a reorganization or a file move, docs/contribute/exercises.md at the right paths, each kata checked (it fails as announced, its "Done when" command exists). Use after a merge that moves or renames files (#499, #526…), before the iTowns workshop (24–27 November 2026), or when the user talks about the katas, the exercises (« exercices ») or the workshop (« atelier »).
---

# isard's katas

`docs/contribute/exercises.md` lists the katas. Some start from a `kata/<name>` branch on origin: **a single
commit on main** that adds the tests to make pass (1, 2, 5, 6) or the test to write (3). A participant runs
`git switch -c <name> origin/kata/<name>`. A branch whose commit touches a path that no longer exists on main is
broken for the workshop.

## 1. Finding what is stale

```sh
cd "$(git rev-parse --show-toplevel)" && git fetch origin
for b in $(git ls-remote origin 'refs/heads/kata/*' | awk '{print $2}' | sed 's#refs/heads/##'); do
  echo "== $b base=$(git merge-base origin/main origin/$b | cut -c1-8) commits=$(git rev-list --count origin/main..origin/$b)"
  git diff --stat origin/main...origin/$b
  git diff --name-only origin/main...origin/$b | while read f; do git cat-file -e origin/main:$f 2>/dev/null || echo "  absent de main : $f"; done
done
```

Then the paths cited by `exercises.md`: every `` `path` `` that looks like a file must exist on main.

## 2. Rebuilding a branch

In a separate worktree in the scratchpad (never in the main checkout):

```sh
git worktree add -B kata/<name> <scratchpad>/kata-<name> origin/main
```

Reapply the **content** of the original commit (`git show origin/kata/<name>`) to the new paths (a moved file:
find it by its content, `git log --follow`, or the trades table of `docs/contribute/domain.md`). The commit
message stays the original one. Check:

- the kata's tests **fail as announced** (the `todo!`, the assertions of the tests to make pass) and nothing else
  breaks: `bun test <file>` or `cargo test -p <crate> <test>`;
- the lint passes on the touched files (`biome`, `cargo fmt --check`, `scripts/lint/inline-tests.ts --check`), since the
  participant will start from there;
- the branch is still **a single commit** on `origin/main`.

## 3. Publishing

Replacing a remote branch is a rewrite: **ask the user** first, giving for each branch
the old and the new commit. Then `git push --force-with-lease=kata/<name>:<old sha> origin kata/<name>`, and remove
the worktree. If the push is refused by the permissions, give the user the exact command (`! cd … && git push …`).

## 4. The docs

`exercises.md`: paths, file names and "Done when" commands up to date; this file lives in the repo, so its
fix goes through a PR (preferably with the rest of the change that moved the files).

## 5. Report

A table branch → stale? → rebuilt (old → new commit) → fails as announced? → pushed?; the paths
fixed in `exercises.md`; what waits for the user's approval.
