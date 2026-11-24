---
name: menage-branches
description: Fait disparaître d'isard les branches qui ne servent plus — à la fin de chaque PR (juste après `gh pr merge`), la branche fusionnée, distante et locale, et son worktree ; sur demande, toutes les branches locales déjà dans main, les worktrees d'agents et les worktrees temporaires — après avoir vérifié que rien ne se perd (pointe locale = tête de la PR fusionnée, aucun changement non commité). À utiliser après un merge, quand l'utilisateur parle de ménage, de branches ou de worktrees en trop, ou quand `git branch` / `git worktree list` est encombré.
---

# Ménage des branches d'isard

Règle du dépôt (2026-11-19) : **à la fin d'une PR, sa branche disparaît** — sur origin, en local, et son worktree.
Les PR sont squash-mergées : `git branch --merged` ne les voit pas, d'où la vérification par la PR ci-dessous.

## Ce qu'on ne supprime jamais

- `main`, et les branches `kata/*` (branches de l'atelier sans PR ; skill `katas`) ;
- une branche sans PR qui a des commits hors de main (`git rev-list --count main..<b>` > 0) : travail non livré,
  la signaler à l'utilisateur ;
- un worktree avec des changements non commités (`git -C <wt> status --porcelain` non vide) : le signaler, ne pas
  forcer ;
- la branche d'un worktree où une autre session travaille (fichiers modifiés depuis quelques minutes, rebase ou merge
  en cours) ;
- une branche dont la pointe locale **n'est pas** la tête de sa PR fusionnée ni une ancêtre : des commits après le
  merge, donc perdus si on supprime. Les montrer à l'utilisateur.

## 1. À la fin d'une PR (après le merge)

```sh
gh pr merge <n> --repo IGNF/isard --squash --delete-branch   # supprime aussi la branche sur origin
```

Puis, depuis le dépôt principal (le premier chemin de `git worktree list`), jamais depuis le worktree qu'on supprime :

```sh
b=<branche>; head=$(gh pr view <n> --repo IGNF/isard --json headRefOid -q .headRefOid)
tip=$(git rev-parse "$b")
[ "$tip" = "$head" ] || git merge-base --is-ancestor "$tip" "$head" || echo "STOP: commits after the PR"
wt=$(git worktree list --porcelain | grep -B2 "branch refs/heads/$b$" | head -1 | sed 's/worktree //')
[ -n "$wt" ] && [ -z "$(git -C "$wt" status --porcelain)" ] && git worktree remove -f -f "$wt"   # -f -f: verrouillé
git branch -D "$b"; git branch -D "worktree-${wt##*/}" 2>/dev/null   # la branche de l'agent, s'il y en a une
git worktree prune; git fetch --prune origin
```

Un merge fait par quelqu'un d'autre ou sans `--delete-branch` : `git push origin --delete <b>` après la même
vérification (sortie de la machine, mais c'est la règle décidée : pas besoin de redemander).

## 2. Ménage général (sur demande)

1. La liste : `gh pr list --repo IGNF/isard --state all --limit 200 --json headRefName,state,number,headRefOid`,
   croisée avec `git for-each-ref refs/heads` et `git worktree list --porcelain` (branche, PR, commits d'avance,
   worktree, changements non commités).
2. À supprimer : les branches dont la PR est `MERGED` et dont la pointe est la tête de la PR (ou une ancêtre) ; les
   branches `worktree-agent-*` et autres à 0 commit d'avance sur main ; les worktrees détachés des scratchpads de
   sessions passées (`/private/tmp/claude-*/…/scratchpad/*`), s'ils sont propres.
3. Une branche supprimée sans worktree (pointe inconnue après coup) : sa pointe se retrouve parmi les commits
   inaccessibles (`git fsck --unreachable --no-reflogs`), à comparer à la tête de sa PR.
4. Le compte rendu : un tableau branche → PR → vérification → supprimée ou gardée (et pourquoi).

Si un `.claude/CLAUDE.md` local (non versionné) suit l'état des issues : mettre à jour la ligne de l'issue (« merged (#n) ») une fois la branche partie.
