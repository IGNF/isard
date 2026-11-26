---
name: port-check
description: Vérifie un changement du rendu sur les deux backends du moteur wgpu — build, `bun run port` en WebGPU et en fallback WebGL2, comparaison avec le rendu de main. À utiliser après un changement du dessin, d'un shader ou d'une texture du moteur (crates/renderers/wgpu), avant de le committer, ou quand l'utilisateur demande de vérifier un exemple en WebGPU, sur le fallback, ou de comparer à main.
---

# Vérifier un rendu sur WebGPU et sur le fallback WebGL2

Le moteur (`crates/renderers/wgpu`, issue #146, fusionné par la PR #147) est construit deux fois : `isard_webgpu` et
`isard_webgl2` (feature `webgl`). WebGPU est la cible principale ; une limite du seul fallback WebGL2 est acceptable si
elle est notée. `crates/renderers/wgpu/README.md` fait foi (où sont les choses, pièges rencontrés) : relire « Pitfalls
met » avant de commencer.

## 1. Construire

```sh
bun run build      # isard_webgpu, isard_webgl2 et le reste ; lire tout le tableau des tailles
```

Le build échoue sur une erreur WGSL seulement si naga la voit ; les autres arrivent comme erreurs GPU dans la console,
que `bun run port` rapporte. Les erreurs de wgpu-hal sur GL (`log::error!`) n'arrivent **pas** dans la console : un
rendu noir ou vide sur le fallback sans aucune erreur est le signe d'un piège GL silencieux.

## 2. Lancer les exemples touchés

```sh
bun run port <exemples>                       # WebGPU puis le fallback WebGL2 (WebGPU caché à la page)
bun run port <ex> --renderer=webgl2           # un seul rendu
bun run port <ex> --camera='{"zoom":15,"pitch":60}'   # la vue où le changement se voit (map.setCamera)
bun run port <ex> --query='?…' --size=640x400 # comme un test visuel (même taille que les baselines)
bun run port <ex> --wait=15000                # plus de temps de chargement (photomaillages, panoramas)
```

Les versions React Native (`react-native/<ex>`) chargent isard depuis jsDelivr : `port` leur sert le build local,
comme les tests visuels ; la capture s'appelle alors `port-react-native-<ex>-<rendu>.png`. Leur carte est dans une
iframe : `--camera` n'y règle pas la vue.

`--camera` est évalué tel quel après `setCamera(` : on peut y glisser un appel de plus sur la carte
(`--camera='{}); window.__isardMaps[0].setSun({azimuth:250,altitude:15}'`) pour régler un état sans toucher à
l'exemple.

Linux : `CHROME_PATH=…`, `--angle=vulkan` pour le GPU en headless, `https_proxy` derrière le proxy IGN. Les captures
`port-<exemple>-<rendu>.png` sont écrites dans le dossier courant : lancer depuis le scratchpad, et les **regarder**
avec Read, pas seulement lire la sortie. Une image côte à côte (WebGPU | WebGL2) se compare mieux.

Pour chaque exemple et chaque rendu, relever :
- les erreurs de la page et les avertissements WebGL (`INVALID_OPERATION…`) ;
- ce que montre la capture : le changement visible, rien de cassé autour (labels, relief, ombres, nuit).

Choisir les exemples qui exercent le changement, plus `basic relief globe` comme garde-fous. Un rendu se vérifie aussi
en mouvement et de nuit quand il a un rendu nocturne (`vector-night`).

## 3. Comparer avec main

La référence est le rendu de main :
- **baseline visuelle** quand l'exemple en a une : `tests/visual/baseline/<exemple>.png` (640×400, fallback WebGL2
  sous SwiftShader, données enregistrées), donc `--size=640x400` et la même query ; les données réelles peuvent
  différer des fixtures, ne comparer que ce que le changement dessine ;
- sinon **main construit à part**, dans le scratchpad :
  `git worktree add <scratchpad>/main-wt main`, `bun install` dedans,
  `CARGO_TARGET_DIR=<scratchpad>/target-main bun run build` (un `target-main` dans le dépôt est indexé par l'IDE),
  copier `scripts/test/port.ts` dans son `scripts/`, puis la même capture à la même caméra ; supprimer après
  (`git worktree remove --force …`).

Mesurer l'écart avec pixelmatch (dans les devDependencies) plutôt qu'à l'œil, et le donner en % de pixels dans le
message de commit (« as main's (0.02 % of the pixels apart) »). Un écart qui reste : le comprendre (précision, ordre de
dessin, différence voulue) avant de l'accepter.

`bun run test:visual` ne teste que le fallback WebGL2 (pas de WebGPU sous SwiftShader) : le lancer aussi sur les
exemples touchés. Un résultat qui alterne entre deux valeurs stables d'un run à l'autre est un état qui dépend de
l'ordre d'arrivée (relief, tuiles, relectures asynchrones), pas du bruit : en chercher la cause avant de régénérer.
Une baseline régénérée sur Mac peut s'écarter de celle des runners IGNF (vector-3d : 0,51 %) ; les images de la CI
se récupèrent par `gh run download <id> --repo IGNF/isard -n visual-diffs-<n>`.

## 4. Pièges du fallback WebGL2 déjà rencontrés

- wgpu-hal devine le type GL d'une texture à sa création d'après ses couches : une couche → 2D, six couches carrées →
  cube map ; une vue `D2Array` dessus lit du noir. Toujours `render::array_layers(n)`.
- Pas de sampler de comparaison sur un tableau de profondeur : comparer à la main dans des couches couleur.
- Deux `@group(0) @binding(0)` dans un même module WGSL : refusé, séparer les modules.
- Les couches personnalisées (`addCustomLayer`) ne sont pas dessinées sur le fallback, par choix.

## 5. Performance

Un changement du dessin se mesure (`bun run profile <ex>`, `PROFILE=1 bun run build` pour les temps GPU par partie) :
voir la skill `perf-mesure`.

## 6. Compte rendu et commit

Donner un tableau exemple × rendu (erreurs, écart à main) et les captures utiles. Un piège wgpu/WGSL/naga nouveau va
en une ligne dans « Pitfalls met » de `crates/renderers/wgpu/README.md`. Le message de commit dit quoi et comment, les
exemples vérifiés et l'écart à main. Jamais de mention de Claude ni d'IA (pas de Co-Authored-By).
