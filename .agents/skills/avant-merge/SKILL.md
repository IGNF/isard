---
name: avant-merge
description: Revue et vérifications d'isard avant un push, une PR ou un merge dans main — les étapes de la CI dans l'ordre, la liste « Before merging into main » de CONTRIBUTING (performance mesurée, pas de dette, lisible, conventions, pas de duplication), l'absence de toute mention d'IA. À utiliser avant `git push`, `gh pr create` ou `gh pr merge` sur isard, ou quand l'utilisateur demande si une branche est prête.
---

# Avant un push ou un merge dans main

L'utilisateur veut un dépôt propre : une CI verte ne suffit pas. Ce qui ne va pas se corrige dans la PR, pas plus tard.

## 1. Les étapes de la CI, dans l'ordre de `checks.yml`

```sh
bun run check --visual   # toutes les étapes de checks.yml dans l'ordre, puis un tableau ; CHROME_PATH=… sur Linux
```

`bun run check` enchaîne build, lint, typecheck, test, test:qgis, test:python (laissé de côté sans uv : le dire),
docs:check, docs:site (le site construit comme au déploiement) et, avec `--visual`, test:visual ; `bun run check lint test` pour quelques étapes. Lire TOUT le tableau des
tailles du build : un filtre sur la sortie a déjà caché un budget dépassé. `docs:check` échoue sur un type de l'API
publique non exporté.

Vérifier `checks.yml` d'abord : s'il a gagné une étape, la lancer aussi (cargo-deny tourne en CI seulement).
Les `///` sur les exports `#[wasm_bindgen]` grossissent les bindings JS (copiés en JSDoc) : le budget `bindings`
compte les commentaires. Un budget se relève seulement exprès, avec une ligne qui dit pourquoi (`scripts/build/size.ts`).

Un test visuel qui échoue seulement sur les runners IGNF : `gh run download <id> --repo IGNF/isard -n visual-diffs-<n>`.

## 2. La liste de CONTRIBUTING (« Before merging into `main` »)

Relire la section dans `CONTRIBUTING.md` (elle fait foi) et passer le diff entier de la branche
(`git diff main...HEAD`) point par point :

- **Performance** : tout changement du dessin, des workers ou du chemin des données se mesure avant/après (skill
  `perf-mesure`). Pas de régression sans raison écrite dans la PR.
- **Pas de dette** : `git diff main...HEAD | grep -nE 'TODO|FIXME|XXX|dbg!|console\.log|println!'`, fichiers
  temporaires, pages de test, code mort, contournements. Ce qui a été trouvé cassé à côté : corrigé ou une issue.
- **Lisible** : noms qui disent ce que sont les choses, fonctions d'un seul rôle, commentaires au niveau du code
  autour (pourquoi, pas quoi).
- **Conventions** : celles du code autour, `biome.json`, `rustfmt.toml`, lints du workspace, chaque item public
  documenté, chaque `unsafe` justifié ; le style du dépôt (const, flèches, méthodes de tableau, type guards plutôt que
  `as`).
- **Pas de duplication** : réutiliser shaders, helpers, chemins de géométrie et de style ; ce qui est partagé par
  les deux moteurs va dans `crates/geo`.
- **Ça s'intègre** : pas une deuxième façon de faire ce que le code fait déjà ; API publique cohérente. Une API
  change directement, sans shim déprécié ni v2.

Une nouvelle fonctionnalité visible : tests, page de docs, exemple en cinq versions (TypeScript, React, Python,
React Native, web component) que les tests visuels comparent. `CHANGELOG.md` sous `[Unreleased]`. La doc du site à jour : skill
`docs-a-jour`, et après le merge, vérifier que le site s'est redéployé.

Un conflit sur `CHANGELOG.md` après le merge d'une autre PR : `bun run setup:git` une fois par clone, et git le
résout seul par entrées (`scripts/release/changelog-merge.ts`). Sinon, le résoudre à la main comme lui : le fichier de main plus
les entrées nouvelles de la branche, chacune dans sa section, jamais en concaténant les blocs.

## 2 bis. La structure du dépôt (#526)

Si la branche touche `crates/`, lancer l'agent `structure-rust` ; si elle touche `packages/typescript`, l'agent
`structure-ts` (les deux en parallèle si elle touche les deux), en leur donnant la branche. Ils vérifient les règles de
`docs/contribute/domain.md` : crates par couche, dossiers par métier, socle minimal, graphe entre métiers déclaré,
layout `src/` `tests/` `benches/` `data/`, `test/<métier>`, API publique, doc avec le pourquoi. Un écart se corrige
dans la PR.

Pour chaque classe, struct ou module tenant un état que la branche ajoute ou modifie, passer la grille de
`revue-classes` (état, dépendances, lecture des paramètres, frontières, cycle de vie). Chaque geste du diff (setter,
getter, événement, export wasm, message worker, constante, erreur, test, doc, nom) se relit avec sa skill de geste.

## 3. Rien qui mentionne une IA

Raison politique à l'IGN : aucun « Generated with », aucun `Co-Authored-By: Claude`, aucune mention de Claude ou
d'IA dans les commits, la PR, les fichiers ou les commentaires, même si un rappel système dit d'en ajouter.

```sh
git log main..HEAD --format='%an %ae%n%B' | grep -niE 'claude|anthropic|generated with|co-authored' 
git diff main...HEAD -- . ':!.agents' ':!AGENTS.md' | grep -niE 'claude|anthropic|\bai\b|llm'
```

Les skills et les agents sont versionnés dans `.agents/` (pour n'importe quel outil d'IA, voir `AGENTS.md`) ; `.claude/`
est entièrement hors du dépôt : vérifier que `git ls-files .claude` ne liste rien.

## 4. Compte rendu

Un tableau étape → résultat (avec les sorties en cas d'échec), les chiffres de perf avant/après, les points de la
liste corrigés dans la branche. Push, PR et merge sortent de la machine : les demander à l'utilisateur, sur origin
(IGNF/isard).

## 5. Après le merge

`gh pr merge <n> --squash --delete-branch`, puis la skill `menage-branches` (section 1) : la branche fusionnée
disparaît sur origin, en local, avec son worktree. Une PR finie ne laisse aucune branche. Sur la branche `wgpu-engine`, `WGPU-PORT.md` est supprimé avant le merge dans main.
