---
name: branch-cleanup
description: Removes from isard the branches that are no longer used — at the end of each PR (right after `gh pr merge`), the merged branch, remote and local, and its worktree; on request, all local branches already in main, the agents' worktrees and the temporary worktrees — after checking that nothing is lost (local tip = head of the merged PR, no uncommitted changes). Use after a merge, when the user talks about cleaning up (« ménage »), about too many branches or worktrees, or when `git branch` / `git worktree list` is cluttered.
---

# Cleaning up isard's branches

Repo rule (2026-11-19): **at the end of a PR, its branch disappears** — on origin, locally, and its worktree.
PRs are squash-merged: `git branch --merged` does not see them, hence the check through the PR below.

## What is never deleted

- `main`, and the `kata/*` branches (workshop branches without a PR; skill `katas`);
- a branch without a PR that has commits outside main (`git rev-list --count main..<b>` > 0): undelivered work,
  report it to the user;
- a worktree with uncommitted changes (`git -C <wt> status --porcelain` not empty): report it, do not
  force;
- the branch of a worktree where another session is working (files modified in the last few minutes, rebase or merge
  in progress);
- a branch whose local tip **is not** the head of its merged PR nor an ancestor of it: commits after the
  merge, so lost if deleted. Show them to the user.

## 1. At the end of a PR (after the merge)

```sh
gh pr merge <n> --repo IGNF/isard --squash --delete-branch   # also deletes the branch on origin
```

Then, from the main repo (the first path of `git worktree list`), never from the worktree being deleted:

```sh
b=<branch>; head=$(gh pr view <n> --repo IGNF/isard --json headRefOid -q .headRefOid)
tip=$(git rev-parse "$b")
[ "$tip" = "$head" ] || git merge-base --is-ancestor "$tip" "$head" || echo "STOP: commits after the PR"
wt=$(git worktree list --porcelain | grep -B2 "branch refs/heads/$b$" | head -1 | sed 's/worktree //')
[ -n "$wt" ] && [ -z "$(git -C "$wt" status --porcelain)" ] && git worktree remove -f -f "$wt"   # -f -f: locked
git branch -D "$b"; git branch -D "worktree-${wt##*/}" 2>/dev/null   # the agent's branch, if there is one
git worktree prune; git fetch --prune origin
```

A merge done by someone else or without `--delete-branch`: `git push origin --delete <b>` after the same
check (it leaves the machine, but it is the decided rule: no need to ask again).

## 2. General cleanup (on request)

1. The list: `gh pr list --repo IGNF/isard --state all --limit 200 --json headRefName,state,number,headRefOid`,
   crossed with `git for-each-ref refs/heads` and `git worktree list --porcelain` (branch, PR, commits ahead,
   worktree, uncommitted changes).
2. To delete: the branches whose PR is `MERGED` and whose tip is the PR's head (or an ancestor of it); the
   `worktree-agent-*` branches and others 0 commits ahead of main; the detached worktrees in past sessions'
   scratchpads (`/private/tmp/claude-*/…/scratchpad/*`), if they are clean.
3. A branch deleted without a worktree (tip unknown afterwards): its tip can be found among the unreachable
   commits (`git fsck --unreachable --no-reflogs`), to compare with its PR's head.
4. The report: a table branch → PR → check → deleted or kept (and why).

If a local (unversioned) `.claude/CLAUDE.md` tracks the issues' state: update the issue's line ("merged (#n)") once the branch is gone.
