---
name: katas
description: Garde les katas de l'atelier isard à jour — les branches kata/* (un commit sur main : les tests qui échouent ou le test à écrire) refaites sur le main actuel après une réorganisation ou un déplacement de fichiers, docs/contribute/exercises.md aux bons chemins, chaque kata vérifié (il échoue comme annoncé, sa commande « Done when » existe). À utiliser après un merge qui déplace ou renomme des fichiers (#499, #526…), avant l'atelier iTowns (24–27 novembre 2026), ou quand l'utilisateur parle des katas, des exercices ou de l'atelier.
---

# Les katas d'isard

`docs/contribute/exercises.md` liste les katas. Certains partent d'une branche `kata/<nom>` sur origin : **un seul
commit sur main** qui ajoute les tests à faire passer (1, 2, 5, 6) ou le test à écrire (3). Un participant fait
`git switch -c <nom> origin/kata/<nom>`. Une branche dont le commit touche un chemin qui n'existe plus sur main est
cassée pour l'atelier.

## 1. Trouver ce qui est périmé

```sh
cd "$(git rev-parse --show-toplevel)" && git fetch origin
for b in $(git ls-remote origin 'refs/heads/kata/*' | awk '{print $2}' | sed 's#refs/heads/##'); do
  echo "== $b base=$(git merge-base origin/main origin/$b | cut -c1-8) commits=$(git rev-list --count origin/main..origin/$b)"
  git diff --stat origin/main...origin/$b
  git diff --name-only origin/main...origin/$b | while read f; do git cat-file -e origin/main:$f 2>/dev/null || echo "  absent de main : $f"; done
done
```

Puis les chemins cités par `exercises.md` : chaque `` `chemin` `` qui ressemble à un fichier doit exister sur main.

## 2. Refaire une branche

Dans un worktree à part du scratchpad (jamais dans le checkout principal) :

```sh
git worktree add -B kata/<nom> <scratchpad>/kata-<nom> origin/main
```

Réappliquer le **contenu** du commit d'origine (`git show origin/kata/<nom>`) aux nouveaux chemins (un fichier déplacé :
le retrouver par son contenu, `git log --follow`, ou la table des métiers de `docs/contribute/domain.md`). Le message
de commit reste celui d'origine. Vérifier :

- les tests du kata **échouent comme annoncé** (le `todo!`, les assertions des tests à faire passer) et rien d'autre
  ne casse : `bun test <fichier>` ou `cargo test -p <crate> <test>` ;
- le lint passe sur les fichiers touchés (`biome`, `cargo fmt --check`, `scripts/lint/inline-tests.ts --check`), puisque le
  participant partira de là ;
- la branche est toujours **un seul commit** sur `origin/main`.

## 3. Publier

Remplacer une branche distante est une réécriture : **le demander à l'utilisateur** avant, en donnant pour chaque branche
l'ancien et le nouveau commit. Puis `git push --force-with-lease=kata/<nom>:<ancien sha> origin kata/<nom>`, et retirer
le worktree. Si le push est refusé par les permissions, donner la commande exacte à l'utilisateur (`! cd … && git push …`).

## 4. La doc

`exercises.md` : chemins, noms de fichiers et commandes « Done when » à jour ; ce fichier vit dans le dépôt, donc sa
correction passe par une PR (avec le reste du changement qui a déplacé les fichiers, de préférence).

## 5. Compte rendu

Un tableau branche → périmée ? → refaite (ancien → nouveau commit) → échoue comme annoncé ? → poussée ? ; les chemins
corrigés dans `exercises.md` ; ce qui attend l'accord de l'utilisateur.
