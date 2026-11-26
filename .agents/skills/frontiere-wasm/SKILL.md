---
name: frontiere-wasm
description: "Comment une valeur traverse la frontière Rust ↔ JavaScript d'isard (wasm-bindgen) — typed arrays à plat, classe wasm_bindgen avec free(), petit objet js::object typé, Result en exception — et où vivent les exports. Quelle forme choisir, pas les étapes (celles-ci : ajouter-un-export-wasm). À utiliser en concevant ce qu'une méthode renvoie au TypeScript (une feature pickée, des stats, une tuile), en relisant un appel map.engine.*, et quand l'utilisateur demande comment Rust renvoie un objet JS."
---

# La frontière wasm

## Choisir la forme d'après ce qui traverse

| Ce qui traverse | Forme | Exemple dans main |
|---|---|---|
| beaucoup de nombres (points, styles, tuiles, ids) | `&[T]` en entrée, `Vec<T>` en sortie : des typed arrays, **à plat** (`[z, x, y, z, x, y…]`) | `vectorTilesInView` (`crates/renderers/wgpu/src/engine.rs:388`) |
| plusieurs tableaux calculés ensemble | une struct `#[wasm_bindgen]` avec une méthode par tableau ; côté JS, **`free()` obligatoire**, sinon la mémoire wasm fuit | `TessellatedTile` (`crates/core/src/module.rs:13`), libéré dans `decoding/basemap/geometry.ts` |
| un petit résultat rare (une feature pickée, des stats) | `crate::js::object(&[…])` avec `unchecked_return_type = "…"`, et son type TypeScript déclaré à côté | `networkStats` (`crates/renderers/wgpu/src/render/layers/network/bindings.rs:120`) |
| un échec | `Result<T, host::Error>`, qui devient une exception JS | `setVectorTileMesh` (`…/vectors/bindings.rs:197`) |

## Règles

- **Pas de sérialisation automatique** (`serde-wasm-bindgen`, objet JS par élément) sur un chemin de données : c'est
  lent sur des milliers de features, et ça grossit le wasm. Mesurer avant d'en introduire une ailleurs (`perf-mesure`).
- **Pas d'appel par élément** : un appel wasm par tuile ou par lot, jamais par feature ni par point.
- **Pas de relecture du moteur pour un paramètre** (`parametres-lisibles`).
- **Un `unchecked_return_type` n'est pas vérifié** : si la forme de l'objet change, le TypeScript ne le voit pas. On le
  garde pour le rare, et on le teste.
- **Les exports vivent dans le crate de binding** (aujourd'hui `isard-wgpu`, dans la cible `isard-bindings`). Un crate
  pur (core, geodesy, formats) n'importe jamais `wasm_bindgen`, `js_sys` ni `web_sys`. L'exception actuelle, le module
  `isard_tess` dans `crates/core/src/module.rs`, est à sortir dans la cible.
- **L'API publique se déclare en Rust** (`crates/engine/src/public`, wasm-facade). On n'écrit pas à la main dans le SDK
  une signature qui existe déjà en Rust.
- **Trop d'arguments positionnels** (plus de 6), c'est le signe d'une struct manquante : grouper les tableaux d'une même
  notion (une tuile, une couche) en une struct `#[wasm_bindgen]` ou en un seul buffer décrit par un layout.

## Signaux d'alerte

- Un `#[expect(clippy::too_many_arguments)]` sur un nouvel export.
- Un `TessellatedTile` (ou une autre classe wasm) jamais `free()`.
- `JsValue` renvoyé sans `unchecked_return_type`.
- Un `map.engine.x()` appelé dans une boucle sur les features.
