---
name: perf-mesure
description: Mesure la performance d'isard avant/après un changement — frames, CPU du thread principal, temps GPU par partie, tâches longues, mémoire, chargement, image en plein mouvement — avec `bun run perf` et `bun run profile`, contre main. À utiliser après tout changement du dessin, des workers ou du chemin des données, avant de dire qu'une fonctionnalité est finie, ou quand l'utilisateur parle de fps, lenteur, saccades, mémoire ou profil.
---

# Mesurer la performance d'isard

La performance est essentielle : c'est ce qu'isard vend face à iTowns et MapLibre. Une fonctionnalité de rendu
n'est pas finie tant qu'elle n'est pas mesurée contre le chemin existant.

## 1. Une référence

Mesurer la même chose sur main (ou le commit d'avant) et sur la branche, sur la même machine, le même réseau, à la
suite. Main à part : `git worktree add ../isard-main main`, `bun install && bun run build` dedans, puis les mêmes
commandes ; `git worktree remove ../isard-main` après. Les chiffres varient d'une fois à l'autre : lancer deux fois,
et ne conclure que sur un écart qui dépasse ce bruit.

### Une seule mesure à la fois sur la machine

Deux mesures en même temps, ou une mesure pendant un build (le sien, celui d'un autre agent, d'une autre session), se
faussent : les chiffres ne valent rien. C'est arrivé avec deux agents en parallèle sur #526. Toute mesure (`perf`,
`profile`, première image, `cargo bench`) passe par un verrou commun et vérifie qu'aucun build ne tourne :

```sh
L=/tmp/isard-perf.lock
until mkdir $L 2>/dev/null; do sleep 15; done
pgrep -fl "rustc |wasm-opt|scripts/build/build.ts|vitepress build|scripts/perf/perf.ts|scripts/perf/profile.ts|cargo bench" | grep -v pgrep && echo "occupé : attendre"
<la mesure>
rmdir $L
```

Une mesure pendant laquelle un build ou une autre mesure a démarré (le surveiller pendant le run) se jette et se
refait. Une mesure prise pendant qu'un autre programme charge la machine est « sous charge » : à refaire sur une machine calme.

## 2. Les outils

```sh
bun run build                       # d'abord
bun run perf                        # exemples 3D vecteur jour/nuit et vents : drag, frames, tâches longues, heap,
                                    # draw calls ; puis carte immobile (doit tomber à 0 frame)
bun run perf <exemples> --headed    # dans une fenêtre, le vrai GPU
bun run perf --renderer=webgl2      # sur le fallback WebGL2 (WebGPU caché à la page)
bun run perf --report               # un map.report() pendant le drag : son coût, son dernier tiers, son diagnostic
bun run perf moves                  # mouvements du benchmark (#138), isard puis MapLibre (`bun run build:bench`)
bun run profile <exemples>          # par phase (pan, zoom, rotation, inclinaison) : fps, draw calls, CPU et GPU / frame
PROFILE=1 bun run build             # pour avoir le temps GPU par partie (backdrop, sol, chaque couche, ombres)
bun run profile <ex> --parts        # ces parties phase par phase
bun run profile <ex> --before='map.setSun(undefined)'   # ce que coûte une partie
bun run profile --url=http://…      # une application servie ailleurs (geo-reach, geo-flood)
```

Linux : `--angle=vulkan` (headless sur GPU), `CHROME_PATH`, `https_proxy`. Headless Chromium sur le GPU Intel :
`--use-angle=gl-egl --enable-gpu --ignore-gpu-blocklist`.

Lire le profil pour savoir où est la limite : beaucoup de draws et de changements d'état, des millisecondes de CPU
→ limité par le CPU et l'API ; temps GPU par frame élevé → limité par le GPU.

## 3. Ce que les scripts ne montrent pas

- **Image en plein mouvement** : une capture pendant un long déplacement (tuiles périmées, trous, labels qui
  clignotent) ; la regarder.
- **Chargement** : temps jusqu'à la première image complète, et mémoire wasm + heap JS après chargement.
- **Fonctions wasm nommées** dans un profil CPU : reconstruire le cœur avec `wasm-opt -O3 -g` (sans
  `--strip-debug`), le substituer dans `examples/dist/` le temps de la mesure, puis rebuild normal. Ou
  `PROFILE=1 bun run build`, qui garde les noms.
- **Thread principal tenu par les uploads** : `queue.write_buffer` de plusieurs Mo passe par le buffer de transfert
  du GPU process (`CommandBufferProxyImpl::WaitForToken` dans une trace) ; préférer `create_buffer_init`.

## 4. Compte rendu

Un tableau avant / après par exemple et par phase : fps et intervalle des frames (médiane, p95, pire), CPU / frame,
GPU / frame (et la partie qui bouge), draw calls, tâches longues, heap et mémoire wasm, frames à l'arrêt. Dire la
machine et le rendu (WebGPU, fallback WebGL2). Une régression : la comprendre et la corriger, ou l'écrire dans la PR
avec sa raison. Les tailles de modules restent dans leurs budgets (`scripts/build/size.ts`).
