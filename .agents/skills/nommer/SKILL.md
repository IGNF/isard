---
name: nommer
description: Les règles de nommage d'isard pour un type, une classe, une fonction, un module, un champ, une constante, un fichier, en Rust et en TypeScript — anglais, mêmes mots dans les deux langages, un nom pour un seul type, le contenu plutôt que le rôle vague, les paires set/get, les noms de MapLibre. À utiliser en créant ou en renommant n'importe quel identifiant ou fichier, et quand un nom (utils, context, state, Renderer, Grid) ne dit pas ce qu'il contient.
---

# Nommer

## Les règles

1. **En anglais** dans le code. Les notes et les skills sont en français ; les termes techniques y restent en anglais
   (draw call, worker, upload).
2. **Les mêmes mots en Rust et en TS** : `vector_tiles_in_view` et `vectorTilesInView`, `set_vector_tile_mesh` et
   `setVectorTileMesh`. Les noms des métiers sont les mêmes partout (`docs/contribute/domain.md`, règle 3) :
   `cartography`, `relief`, `city`, `lidar`, `weather`…
3. **Un nom pour un seul type** dans tout le dépôt. Aujourd'hui `Grid` en désigne 7, `Memory` 3, `Node` 3, `Frame` 2 :
   avant de créer un type, `grep` son nom ; s'il existe, en prendre un plus précis (`GeoidGrid`, `TileGrid`).
4. **Le nom dit le contenu, pas un rôle vague.** À éviter : `utils`, `common`, `core`, `helpers`, `manager`,
   `context`, `state`, `data` seul. Le `Renderer` du worker (`decoding/basemap/tiles.ts`) est une clé de style avec
   ses couches, pas un renderer : un nom trompeur coûte plus qu'un nom long.
5. **L'unité dans le nom** d'une constante ou d'un champ numérique quand le type ne la porte pas : `UPLOAD_MS`,
   `cachedMegabytes`, `heightMetres`.
6. **Les paires** : `setX` et `getX` (ou une propriété `x`), `add` et `remove`, `on` qui rend `off`. Un booléen se lit
   comme une question : `isDraped`, `hasRelief`, `visible`.
7. **Les noms de MapLibre** quand on imite MapLibre : `setPaintProperty`, `source-layer`, `fill-extrusion`. Un
   utilisateur de MapLibre doit les retrouver.
8. **Un fichier porte le nom de sa notion principale**, au singulier ou au pluriel comme la notion : `vectors.ts` pour
   la couche de vecteurs, `workerpool.ts` pour le pool.

## Renommer

On renomme partout d'un coup (Rust, TS, docs, exemples, skills), dans la même PR, sans alias de compatibilité (pas de
shim déprécié). Pour un symbole Rust, le renommage de l'IDE (`rename_refactoring`) ; ensuite, `grep` de l'ancien nom
jusqu'à zéro résultat.

## Erreurs fréquentes

- Un nom générique (`update`, `refresh`, `recut`) pour trois actions proches sur le même objet : on ne sait plus
  laquelle appeler.
- Un acronyme écrit de deux façons (`Mvt` et `MVT`, `Url` et `URL`) : suivre le reste du fichier.
