---
name: documenter-une-api
description: Comment documenter un élément public ou interne d'isard (doc comment TS et Rust, attributs de wasm-facade, CHANGELOG, site de doc) — ce que la doc dit, dans quel ordre, où elle vit une seule fois. À utiliser en ajoutant ou en changeant une fonction, une méthode, une option, un export, une constante, et avant un commit qui touche l'API publique.
---

# Documenter une API

## Le commentaire

- **En anglais, en phrases**, sur chaque élément public (en Rust, le lint l'impose). Il dit, dans cet ordre :
  1. ce que c'est ou ce que ça fait, du point de vue de l'appelant ;
  2. les unités et les repères (`Mercator [0, 1]`, `degrees`, `CSS pixels`, `ms`) ;
  3. la valeur par défaut, entre parenthèses : `(default 70)` ;
  4. le pourquoi d'un choix qui n'est pas évident, avec le chiffre quand il y en a un.
- **Rust** : `# Errors` quand la fonction renvoie un `Result`, `# Panics` si elle peut paniquer (à éviter).
- **`@internal`** en TS pour ce que seule la bibliothèque appelle : il disparaît de la référence.
- **La doc ne répète pas le nom** (`/** The opacity */` sur `opacity`). Elle dit ce que le nom ne dit pas.

## Une seule source

- **Une API déclarée en Rust** (`crates/engine/src/public/`) se documente dans le commentaire Rust : wasm-facade le
  reporte en TS, React, Python et dans la référence. On ne réécrit pas la doc dans le SDK.
- **Un contrat se documente dans son type**, pas dans un commentaire à côté d'un champ optionnel (« set by its
  `VectorTiles` ») : voir `revue-classes`, contrôle 3.

## Hors du code

1. **CHANGELOG.md**, section `[Unreleased]`, sous `Added`, `Changed` ou `Fixed`, une phrase du point de vue de
   l'utilisateur.
2. **Le site** (guide, page de la couche, `docs/api.md`, exemple) : skill `docs-a-jour`.
3. **Une décision d'architecture** se consigne avec son pourquoi (`decision-architecture`), pas dans un commentaire de
   code.

## Erreurs fréquentes

- Une doc écrite en TS pour une option déclarée en Rust : deux textes qui divergent.
- Une unité absente (« the delay » : en ms, en s ?).
- Un commentaire qui raconte l'historique (« used to be … ») : c'est le rôle de git.
