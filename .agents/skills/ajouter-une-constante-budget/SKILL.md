---
name: ajouter-une-constante-budget
description: Les étapes pour ajouter ou changer une constante de budget ou de réglage fin d'isard (délai en ms, mémoire en Mo, nombre de tuiles, de threads, de requêtes) — son nom, sa doc avec la mesure qui la justifie, sa place unique, quand elle dépend de la qualité, la mesure avant/après. À utiliser en écrivant ou en modifiant une constante comme UPLOAD_MS, VECTOR_MOVE_REFRESH_MS, PARKED_TILES, CACHE_MB, THREADS, ou un champ de QualitySettings.
---

# Ajouter une constante de budget

## Les étapes

1. **Le nom porte l'unité** : `UPLOAD_MS`, `CACHE_MB`, `PARKED_TILES`, `MOVE_REFRESH_MS`. En MAJUSCULES, en anglais.
2. **La doc dit ce qu'elle borne et pourquoi cette valeur**, avec le chiffre mesuré quand il y en a un :
   ```rust
   /// Threads making the engine's requests … 24, as many as a raster layer asks at once: after a fast flight over the
   /// orthophotos on the globe, everything in view loads in 1.1 to 1.3 s, 1.3 to 2.0 s with 8
   const THREADS: usize = 24;
   ```
   (`apps/native/src/app/network.rs`)
3. **Une seule place, près de son unique utilisateur.** Si deux langages en ont besoin (TS et Rust, web et natif), elle
   vit en Rust, et le TS la reçoit (export, ou valeur déclarée et générée). Deux copies sont deux valeurs qui finissent
   par diverger. Exemples de main à corriger : `OVERZOOM_LEVEL = 18` dans
   `packages/typescript/src/cartography/vectortiles/vectors.ts` et dans `apps/native/src/app/buildings.rs` ;
   `VECTOR_MOVE_REFRESH_MS` (TS) et `MOVE_REFRESH_MS` (natif).
4. **Si elle dépend de l'appareil ou de la qualité**, ce n'est pas une constante : c'est un champ de `QualitySettings`
   (`packages/typescript/src/map/quality.ts:14`, par exemple `cachedMegabytes`), avec sa valeur par qualité.
5. **Changer sa valeur, c'est un changement de performance** : on mesure avant et après contre main (`perf-mesure`), et
   le nouveau chiffre remplace l'ancien dans la doc.

## Erreurs fréquentes

- Un nombre magique dans le code (`setTimeout(…, 250)`) sans constante nommée.
- Une constante copiée dans un second fichier « pour éviter un import ».
- Une doc qui dit seulement ce que dit le nom (« The upload time »), sans pourquoi ni chiffre.
