---
name: ecrire-un-test-de-contrat
description: Comment tester une implémentation d'isard contre une référence extérieure (PROJ, MapLibre, une spécification de format) avec une fixture unique partagée par Rust et TypeScript — générée par un script, versionnée, tolérance écrite dans la fixture. À utiliser quand une notion a une référence reconnue (projections, géoïde, évaluation d'un style, décodage d'un format), quand une notion existe en deux langages, et avant d'en remplacer une implémentation par une autre.
---

# Écrire un test de contrat

Un test de contrat vérifie qu'isard donne **le même résultat qu'une référence extérieure**, sur des cas qu'elle a
calculés. C'est ce qui permet de changer d'implémentation (TS vers Rust, un algorithme pour un autre) sans changer de
comportement.

## Le modèle existant : les projections contre PROJ

- La fixture : `tests/fixtures/crs.json`, à la racine, partagée par les deux langages (#497).
- Elle est générée par un outil, pas écrite à la main : `isard proj-check` (`crates/tools/src/proj.rs`) appelle PROJ.
- Elle est lue par le test Rust (`crates/geodesy/tests/proj.rs`, `crates/core/tests/proj.rs`) et par le test TS
  (`packages/typescript/test/geodesy/crs.test.ts`).

## Les étapes

1. **Choisir la référence** et noter sa version : PROJ, MapLibre GL JS (évaluation des expressions de style), la
   spécification MVT.
2. **Un script génère la fixture** à partir de la référence. Il écrit la version de la référence et la tolérance dans
   la fixture. On le relance pour mettre la fixture à jour ; on ne la retouche jamais à la main.
3. **Une fixture pour tous les langages**, dans `tests/fixtures/`. Chaque implémentation (Rust, TS, wasm) la lit.
4. **Les cas couvrent les bords** : pôles, antimeridien, zooms extrêmes, valeurs absentes, données malformées.
5. **Le test compare dans la tolérance de la fixture**, et en cas d'échec il dit le cas, l'attendu, l'obtenu et
   l'écart.

## Où il en manque un dans main

- L'évaluation du style MapLibre (`packages/typescript/src/style/vectorstyle.ts`, `evaluate`, `filter`) : aucune
  fixture de MapLibre. C'est un préalable pour porter l'évaluation du style en Rust sans changer le rendu.
- Le décodage MVT, qui existe en TS (`data/mvt.ts`) et en Rust (`crates/core/src/data/mvt.rs`) : il faut une fixture
  commune avant d'en retirer un des deux (#536).

## Erreurs fréquentes

- Une fixture générée par isard lui-même : elle teste qu'isard ne change pas, pas qu'il est juste.
- Deux fixtures, une par langage.
- Une tolérance écrite dans le test plutôt que dans la fixture.
