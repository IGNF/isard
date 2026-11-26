---
name: porter-vers-la-cible
description: La marche à suivre pour reprendre du code de l'ancienne base d'isard dans l'architecture cible (le gros nettoyage avant que l'équipe iTowns reprenne le projet) — notion par notion, jamais fichier par fichier, avec un tableau de placement validé avant le code, un test de contrat avant de remplacer une implémentation, et la mesure contre l'ancienne. À utiliser avant de porter, réécrire, déplacer ou supprimer un module, une classe ou un fichier existant vers la nouvelle base, et quand quelqu'un propose de « reprendre X tel quel ».
---

# Porter vers la cible

## Le cadre (décidé le 26/11/2026)

- Les crates de la cible sont dans `crates/` ; les anciens dans `legacy/crates/`, gelés (corrections seulement).
  `isard-geodesy` reste dans `crates/`.
- **Le nouveau n'importe jamais le legacy** (lint). Le legacy peut appeler le nouveau : une notion portée remplace
  aussitôt son ancienne version, et le produit continue de marcher. Les points d'entrée (`apps/`, `packages/`)
  utilisent les deux pendant la transition.
- Pas de date de fin formelle ; environ 15 jours annoncés à l'équipe iTowns.

Le risque d'un portage est de recopier les mélanges de l'ancienne base dans la nouvelle. On ne porte donc pas un
fichier : on porte des **notions**, chacune à sa place.

## Les étapes, dans l'ordre

1. **Lister les notions du fichier source.** Une ligne chacune, avec `fichier:ligne`. Un fichier comme
   `cartography/vectortiles.ts` en contient huit ou plus (chargement du style, pool de workers, choix des tuiles,
   sprites, couche raster, fabrique d'autres métiers…).
2. **Chercher chaque notion ailleurs** (`chercher-avant-d-ecrire`) : beaucoup existent déjà en deux ou trois versions
   (le choix des tuiles en trois, le décodage MVT en deux). Le portage est le moment d'en garder une seule.
3. **Placer chaque notion** (`placer-le-code`) et décider de son sort :

   | Notion | Source (`fichier:ligne`) | Autres versions | Place cible | Sort |
   |---|---|---|---|---|
   | décodage MVT | `data/mvt.ts:302` | `crates/core/src/data/mvt.rs:102` | `layers::vector_tiles` | Rust repris, TS abandonné |

   Le sort est **repris** (déplacé sans changement), **réécrit** (même comportement, autre forme) ou **abandonné**.
   « Repris » exige que la notion passe la grille de `revue-classes` telle qu'elle est.
4. **Relire le tableau** avec `revue-architecture`, puis **le faire valider par un humain avant d'écrire le code**.
   C'est le point de contrôle : un tableau se relit en minutes, un diff en heures.
5. **Avant de remplacer une implémentation par une autre**, un test de contrat qui passe sur l'ancienne
   (`ecrire-un-test-de-contrat`). Il doit passer ensuite sur la nouvelle. Quand il n'existe pas de référence
   extérieure, un **test de caractérisation** : on enregistre ce que fait l'ancienne version sur des cas réels (une
   tuile de Paris, une de la montagne, une vide), puis la nouvelle doit donner la même chose. Un écart voulu se dit et
   se justifie, il ne passe pas en douce.
5 bis. **Une tranche verticale à la fois** : une notion portée de bout en bout (données, calcul, frontière, dessin),
   mesurée et l'ancienne supprimée, avant de passer à la suivante. Pas dix notions à moitié portées en même temps.
6. **Écrire le code** avec les skills de geste (`ajouter-un-setter`, `ajouter-un-export-wasm`…), la classe relue avec
   `revue-classes`.
7. **Mesurer contre l'ancienne** (`perf-mesure`) : rien de plus lent.
8. **Supprimer l'ancienne version** dans le même changement. Deux versions qui coexistent « le temps de migrer »
   finissent par diverger.

## Signaux d'alerte

- « On reprend ce fichier tel quel » : un fichier n'est pas une notion.
- Une notion portée sans avoir cherché ses autres versions.
- Du code écrit avant que le tableau soit validé.
- L'ancienne version laissée en place après le portage.
