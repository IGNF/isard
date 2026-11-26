---
name: placer-le-code
description: Où va une notion, un module ou un fichier dans les crates d'isard — systems, technique ou métier, puis quel crate et quel module, coupé en deux quand la notion a un « comment » et un « quoi », chaque moitié à un seul endroit. À utiliser quand l'utilisateur demande « où mettre » du code, avant d'ajouter ou de déplacer un module, en dessinant ou en modifiant le découpage des crates, ou quand une notion (texte, temps, relief, soleil, formats, géocodage) semble appartenir à deux endroits.
---

# Placer le code

La structure **en vigueur** est dans `docs/contribute/domain.md` et `scripts/lint/trades.json` (elle fait foi pour le code
actuel). La structure **cible**, proposée à l'atelier du 26/11/2026 et encore à confirmer, est résumée plus bas. Les
critères ci-dessous valent pour les deux.

## Les questions, dans l'ordre

Répondre à chacune avant de passer à la suivante ; la première qui tranche donne le niveau.

1. **Ça touche l'extérieur ?** Réseau, fichiers, horloge réelle, threads, GPU, navigateur → **systems** : un port
   (trait, sans implémentation) et ses implémentations (web, native ; un backend de la RHI). Rien d'autre n'appelle
   `js_sys`, `web_sys`, `std::net`, `std::fs` ou une API graphique.
2. **Ça dit *comment* dessiner ou calculer, sans savoir ce qu'est une carte ?** (pas de lon/lat, de date, de style
   MapLibre, de format de données) → **technique**. Sinon → **métier**.
3. **Au métier, quelle nature ?**

   | La notion est… | Crate cible |
   |---|---|
   | repères, projections, géoïde | `isard-geodesy` |
   | la base de toute carte : layers et leur ordre, camera géo, navigation, dates et horloge de la carte | `isard-map` |
   | un **type de données affiché** en continu (tiles, nuage de points, champ, relief, labels, fond) : son format, son adapter, son style | `isard-layers`, un module par type |
   | un **calcul** sur la scène (visibilité, découpe, simulation) | `isard-analysis` |
   | une **question posée à un serveur** et sa réponse (géocodage, itinéraire, altitude en des points, catalogue) | `isard-services`, un trait par service |
   | la logique d'un widget (boussole, échelle, attribution), sans DOM | `isard-widgets` (ou `isard-map`, question ouverte) |

4. **Couper.** Une notion qui a un « comment » et un « quoi » se coupe en deux : le technique dessine, le métier
   décide et règle. Chaque moitié n'existe qu'à **un seul** endroit (tableau suivant).
5. **Dépendances vers le bas.** Métier → technique → systems ; le technique reçoit des **valeurs** (une direction de
   lumière, un delta, des typed arrays), il n'importe jamais le métier. Dans le métier : map n'importe ni layers, ni
   services, ni widgets ; un module d'`isard-layers` n'importe un voisin que par une arête de `trades.json`.
6. **Pas de place évidente ?** C'est une décision d'architecture : la poser (skill `decision-architecture`), ne pas
   créer de crate ni de module « utils » soi-même.

## Les notions partagées (cible du 26/11)

| Notion | Métier (quoi, règles) | Technique (comment) |
|---|---|---|
| Texte | `layers::labels` : quoi étiqueter, texte des attributs, règles le long des lignes, priorités, glyphes PBF et sprites | `scene` + `renderer` : texte SDF (halo compris), shaping, atlas, collisions à l'écran |
| Relief | `layers::relief` : tiles d'élévation, géoïde appliqué | `renderer` : passe de draping |
| Fond | `layers::backdrop` : le corps (Terre, Lune, Mars), son atmosphère | `renderer` : passes atmosphère et ciel |
| Champs | `layers::fields` : le champ et son sens ; `data::grids` : les valeurs, l'interpolation spatiale | `scene` : particules |
| Temps | `map::time` : dates ISO et CF, horloge de la carte, séries de pas, position du soleil | `graphic-engine::time` : heure de frame, delta, animations ; aucune date |
| Budgets | — | `streaming` (chargement, mémoire), `renderer` (uploads par frame) |
| Formats | dans le module du type de données (MVT, COPC, tileset.json, GRIB2…) | `formats` : glTF, meshopt, Draco, KTX2, Basis seulement |
| Service / source | `isard-services` : une requête, une réponse | — ; ce qui s'affiche en continu est une source, dans `isard-layers` |
| Collisions | `map` : l'œil gardé au-dessus du sol | `renderer` : labels à l'écran |

Cible en bref : métier `isard-geodesy`, `isard-map`, `isard-layers`, `isard-analysis`, `isard-services`,
`isard-widgets` ; technique `isard-graphic-engine` (spatial, streaming, scene, renderer, shaders, formats, time),
`isard-data` (features, grids, style) ; systems `isard-system` (ports, web, native), `isard-rhi` (interface, wgpu,
metal, vulkan). Points d'entrée hors niveaux : isard-bindings, SDK, apps/native, tools.

Les modules d'`isard-layers`, un par type de données : `vector_tiles` (MVT, style MapLibre), `city` (extrusions,
models, 3D Tiles), `lidar` (LAS, LAZ, COPC, EPT, Potree), `fields` (GRIB2, NetCDF), `imagery` (panoramas,
projectors), `backdrop`, `labels`, `relief`, `feature_layers`, `xyz` (rasters et terrain en tiles, COG compris) ;
`networks` et `defense` (symbologie) proposés, question ouverte. Un type qui n'y est pas est un nouveau module : le
proposer, ne pas le ranger dans un voisin. Ce qui ne s'affiche pas sur la carte (un compteur d'images par seconde, un
outil de débogage) n'est pas un widget : sa valeur vient du moteur, son affichage des points d'entrée.

## Exemple

« L'animation des nuages d'un GRIB2, un pas par heure » : lecture du GRIB2 et sens du champ → `layers::fields` ;
valeurs de chaque pas → `data::grids` ; série de pas, horloge, facteur entre deux pas → `map::time` ; delta qui fait
avancer l'horloge → `graphic-engine::time` ; le dessin → `scene` / `renderer`. Cinq endroits, aucune notion deux fois.

## Rendre la place visible pour un humain

Un développeur qui ouvre un fichier doit savoir en une ligne s'il est dans le métier ou dans le technique, sans
connaître le reste. Chaque module commence donc par un en-tête de doc dont la première phrase dit sa famille et sa
notion :

```rust
//! Métier · vector_tiles — le style MapLibre lu et évalué en règles par feature ; ne sait pas comment on dessine.
```
```ts
/** Technique · renderer — la file d'upload des tuiles sous un budget par frame ; ne sait pas ce qu'est une carte. */
```

La seconde moitié de la phrase dit **ce que le module ne sait pas** : c'est elle qui empêche le mélange. Un module
dont l'en-tête ne tient pas en une phrase de ce genre mélange deux notions (`revue-classes`, contrôle 1).

Les noms des crates et des dossiers portent la même famille que l'en-tête, et le lint vérifie que le technique
n'importe jamais le métier (`scripts/lint/dependency-rule.ts`, à étendre aux familles de la cible).

## Erreurs fréquentes

- Mettre la même notion des deux côtés (« collisions et texte SDF » dans le moteur *et* dans les labels).
- Un format de données dans le moteur parce qu'il « se décode » (COPC, tileset.json) : il va dans son type de données.
- Un service mis avec les sources (le géocodage de la Géoplateforme est un service ; ses tiles WMTS sont une source).
- Un module qui mélange donnée et traitement (l'arbre et son traversal ; le champ et ses particules).
- Le technique qui importe le métier « juste pour une valeur » (la position du soleil) : passer la valeur.
- Un nom qui ne dit pas son contenu (`utils`, `core`, `common`) : c'est le signe d'un mélange.
