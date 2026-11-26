---
name: ecrire-un-test-unitaire
description: Où et comment écrire un test unitaire dans isard, en Rust et en TypeScript — emplacement imposé par le lint, nom qui dit le comportement, ce qu'on teste (la fonction pure, pas le câblage), valeurs réelles, commandes pour le lancer seul. À utiliser en ajoutant ou en corrigeant une fonction, un setter, un job de worker, un export, et avant de dire qu'un changement est testé.
---

# Écrire un test unitaire

## Où

| Langage | Emplacement | Lancer seul |
|---|---|---|
| Rust | à la fin du module testé : `#[cfg(test)] mod tests { use super::*; … }`. Jamais un `tests.rs` sous `src/` (le lint le refuse, `bun scripts/lint/inline-tests.ts` le remet en place) | `cargo test -p <crate> <nom>` |
| Rust, intégration | le dossier `tests/` du crate (`crates/geodesy/tests/proj.rs`) | `cargo test -p <crate> --test <fichier>` |
| TypeScript | `packages/typescript/test/<métier>/<fichier>.test.ts`, au même chemin que la source | `bun test packages/typescript/test/<métier>/<fichier>.test.ts` |

## Comment

1. **Le nom dit le comportement**, comme une phrase : `fn tiles_nest_in_their_ancestors()`,
   `fn a_building_is_styled_at_its_tile_s_zooms()` (`apps/native/src/app/buildings.rs`).
2. **Un comportement par test**, et le cas limite à côté du cas normal : antiméridien, tuile vide, niveau 0,
   overzoom, `NaN`.
3. **Tester la fonction pure, pas le câblage.** On extrait la règle (choix des tuiles, découpe, évaluation d'un style)
   en fonction et on la teste directement. Si un test a besoin de simuler le moteur, la carte et un worker pour
   vérifier une règle, la règle est au mauvais endroit (`revue-classes`).
4. **Des valeurs réelles** : une vraie tuile (fixture dans le dossier de test du métier), de vraies coordonnées, avec
   la valeur attendue calculée à la main ou par une référence, pas recopiée depuis la sortie du code.
5. **Pour un setter** : set, puis get rend la valeur ; le moteur a reçu un seul appel ; l'événement est parti.
6. **Il échoue d'abord** : on le voit échouer sans le changement (ou avec le bug), puis passer.

## Erreurs fréquentes

- Un test qui recopie l'implémentation (même calcul dans le test et dans le code).
- Un test qui dépend du réseau ou de l'heure : fixture et horloge injectée.
- Un test de performance déguisé en test unitaire : la performance se mesure avec `perf-mesure`, pas avec un `expect` sur
  une durée.
