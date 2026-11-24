---
name: docs-a-jour
description: Garde le site de documentation d'isard (VitePress dans docs/, GitHub Pages privé d'IGNF/isard) à jour avec le code — pages de guide et de couches, api.md, exemples et leur page, barre latérale, vignettes, architecture, roadmap, changelog — puis vérifie qu'il est bien redéployé après un merge dans main. À utiliser dès qu'un changement touche l'API publique, une option, un comportement visible, un exemple ou l'architecture, avant de committer ou dans la revue avant merge, et quand l'utilisateur parle de la doc, du site ou de la GitHub Page.
---

# Garder la documentation à jour

Le site est construit depuis `docs/` (VitePress) par `pages.yml` quand Checks passe sur un push de main, et publié
sur le Pages privé d'IGNF/isard (https://ideal-adventure-zqn6y6p.pages.github.io/, login GitHub). Ce qui est sur main
doit être dans la doc : une fonctionnalité sans sa page n'est pas finie (CONTRIBUTING, « A change » 3.).

## 1. Ce que le changement touche

Partir du diff (`git diff main...HEAD --stat`) et passer cette table :

| Le changement | La doc à mettre à jour |
|---|---|
| Option de `GeoMap.create`, méthode de `GeoMap`, point d'entrée | `docs/api.md` (tableaux) ; la référence est générée par typedoc depuis les déclarations : documenter les items publics |
| Un type nouveau dans l'API publique | l'exporter depuis `packages/isard/src/index.ts`, sinon `docs:check` échoue |
| Une couche ou son style | `docs/layers/<couche>.md`, `docs/layers/styling.md` |
| Fond de carte, relief, données IGN, projections | `docs/guide/basemaps.md`, `geoplateforme.md`, `projections.md` |
| Événements, picking, marqueurs, panoramas | `docs/guide/events.md`, `overlays.md`, `streetview.md` |
| Performance, appareils faibles | `docs/guide/performance.md`, `devices.md` |
| Commandes, build, release, structure du dépôt | `docs/guide/develop.md` (et CONTRIBUTING) |
| Découpage du moteur, crates, workers, passes | `docs/architecture.md` |
| React, Python, React Native | `docs/react/`, `docs/python/`, `docs/mobile/` |
| Une fonctionnalité de la roadmap faite ou commencée | `docs/guide/roadmap.md` (la ligne retirée ou son **Today**) |
| Tout changement visible | `CHANGELOG.md` sous `[Unreleased]` (`docs/changelog.md` le reprend) |

Lire la page avant de l'éditer et écrire dans son style : anglais, phrases qui disent ce que fait la chose et
pourquoi, liens vers les pages voisines, pas de mention d'IA.

## 2. Un exemple nouveau ou changé

Un exemple a quatre versions (`examples/<slug>/main.ts`, `examples/react/<slug>/`, `examples/python/<slug>.py`,
`examples/react-native/<slug>/`), comparées par les tests visuels. Pour la doc :

- `docs/examples/<slug>.md` : un paragraphe, `<LiveExample slug="…" />`, le `code-group` des quatre versions (copier
  la forme d'une page voisine, ex. `viewshed.md`) ;
- `docs/.vitepress/config.ts` : le tableau `examples` (la barre latérale, dans l'ordre de la page des exemples) ;
- `docs/examples/index.md` : sa ligne dans le tableau de sa catégorie (lien et une phrase) ;
- la vignette : `cd apps/mobile && bun run thumbnails <slug>` (`apps/mobile/assets/thumbs/<slug>.jpg`, reprise par
  l'atlas de la page d'accueil) ;
- un nouvel exemple : `bun run test:visual <slug> --record` (ses fixtures et sa baseline ; toujours avec le slug :
  sans, l'enregistrement réécrit tout le jeu).

## 3. Vérifier en local

```sh
bun run docs:check     # typedoc : liens invalides, types non exportés (étape de la CI)
bun run docs:build     # le site entier : liens morts de VitePress, pages des exemples
bun run docs:dev       # pour regarder les pages changées, exemples live compris
```

Ouvrir les pages touchées et un exemple live (la page `/live/<slug>/` dans son cadre) : il doit s'afficher.

## 4. Après le merge dans main

Le site se redéploie seul quand Checks réussit sur le push. Vérifier :

```sh
gh run list --repo IGNF/isard --workflow pages.yml --limit 3
```

Pas de run pour le commit de main (GitHub ne déclenche parfois aucun workflow sur un push) ou un run en échec à
cause d'un aléa : `gh workflow run pages.yml --repo IGNF/isard --ref main`, puis suivre le run. Un échec réel : le corriger par une PR. Le site public graffkevin.github.io/isard est gelé (dépôt archivé) :
ne pas le mettre à jour.

## 5. Branche wgpu-engine (#146)

Le passage au moteur wgpu est la 2.0 : les pages qui changent (couches de sol en WGSL, couches personnalisées avec
le `GPUDevice`, options `wasmUrl`/`coreWasmUrl` retirées, nouveaux modules dans `isard/vite`, architecture) se
mettent à jour avec l'étape « switch » de `WGPU-PORT.md`, pas avant : main garde le moteur WebGL2 et sa doc.
