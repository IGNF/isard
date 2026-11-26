---
name: nouveau-metier
description: La marche à suivre pour ajouter à isard un format, une couche, une source ou un métier entier, de bout en bout et au bon endroit — le métier dans scripts/lint/trades.json, le code Rust et TypeScript dans les dossiers du métier, les tests au bon endroit, les données dans data/, l'exemple en cinq versions, la doc, le CHANGELOG, la mesure contre main. À utiliser quand l'utilisateur demande d'ajouter un format (LiDAR, raster, météo…), une couche, une source de données, un type de géométrie ou un nouveau métier, ou demande « où mettre » du nouveau code.
---

# Ajouter un format, une couche ou un métier

Les règles et leur pourquoi sont dans `docs/contribute/domain.md` (elle fait foi : la relire) ; la table des métiers
dans `scripts/lint/trades.json`. En bref : les crates suivent les couches, les dossiers suivent les métiers, avec les mêmes
noms anglais en Rust, dans le moteur, dans `src/` et `test/` du SDK ; le socle ne garde que ce que tous les métiers
utilisent ; **la performance avant tout**.

## 1. Quel métier ?

Qui s'en sert, quel corps de métier le maintiendra ? Prendre le métier existant de `trades.json` qui le possède
(`geodesy`, `data`, `cartography`, `relief`, `city`, `lidar`, `imagery`, `weather`, `networks`, `defense`,
`analysis`…). Un format d'échange générique va dans `data`. Un **nouveau** métier est une décision du mainteneur : la
proposer avec ce qu'il contiendrait et ses dépendances, ne pas le créer de soi-même.

Les dépendances nouvelles vers d'autres métiers : les déclarer dans `uses` (`trades.json`), dans le même sens côté Rust
et TS, sans cycle. Passer par le socle pour éviter de déclarer une arête est un contournement.

## 2. Une crate ou un dossier ?

Un dossier du métier dans la crate de sa couche, par défaut (`crates/core/src/<métier>/` pour le calcul pur,
`crates/renderers/wgpu/src/render/<métier>/` pour le dessin). Une crate à part seulement si le métier est **chargé à
part** (un module wasm téléchargé seulement quand la carte s'en sert, comme `lidar`, `weather`, `tiles3d`) ou
**possédé à part** (comme `geodesy`). Le décodage d'un format lourd va dans un worker, jamais sur le thread principal.

## 3. Le code

- **Rust** : le calcul et le décodage dans une crate pure (sans wgpu ni navigateur : `scripts/lint/dependency-rule.ts`) ; le
  dessin dans le moteur, par la liste de dessin (`isard_core::draw`, #501), les shaders faits dans
  `render/shaders.rs`. Tests unitaires en ligne à la fin du module (`#[cfg(test)] mod tests { use super::*; … }`), intégration dans `<crate>/tests/`, données et
  fixtures propres dans `<crate>/data/`.
- **TypeScript** : `packages/typescript/src/<métier>/` (source, décodeur, couche, style du métier) ; l'export public
  dans `index.ts` ou le point d'entrée qui convient ; les tests dans `test/<métier>/`, helpers partagés dans
  `test/shared/`. Style du dépôt : const, fonctions fléchées, méthodes de tableau, type guards plutôt que `as`.
- **Une seule implémentation** d'un calcul : pas de formule recopiée en TS d'une crate Rust (passer par son module
  wasm, par lots sur des tableaux typés).

## 4. L'exemple et la doc

- Un exemple dans `examples/<nom>/` en **cinq versions** (TypeScript, React, Python, React Native, web component), que
  les tests visuels comparent ; ses fixtures réseau ; sa vignette.
- La page de la couche ou du format dans `docs/`, `api.md`, la barre latérale (skill `docs-a-jour`) ;
  `packages/react-native/src/methods.ts` régénéré si l'API bouge.
- `CHANGELOG.md` `[Unreleased]`, Added.
- La table des métiers régénérée si `trades.json` change (`bun scripts/lint/trades.ts --write`).

## 5. La mesure et les vérifications

- Skill `perf-mesure` contre main (verrou de mesure) : `bun run perf`, `bun run profile <exemple> --parts`, la
  première image, la mémoire ; le tableau des tailles lu en entier (un budget se relève seulement exprès, avec sa
  ligne d'historique).
- Skill `port-check` si le dessin change (WebGPU et WebGL2).
- Agents `structure-rust` / `structure-ts` sur la branche ; agent `geodesie` si le format touche aux CRS ou aux
  altitudes ; agent `donnees-spatiales` pour l'affichage réel (tuiles, LOD, géoréférencement).
- Skill `avant-merge` avant de demander le push au mainteneur.
