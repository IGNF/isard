---
name: ajouter-un-export-wasm
description: Les étapes pour ajouter ou modifier un appel du moteur exposé au JavaScript (une méthode js_name de Engine, wasm-bindgen) dans isard — où l'écrire, ce que la méthode d'export contient, la doc, la construction, les vérifications, les générés à refaire. À utiliser quand le TypeScript a besoin d'un nouvel appel map.engine.*, quand on change la signature d'un export, et quand on déclare dans crates/engine/src/public un appel engine = "…".
---

# Ajouter un export wasm

La forme des valeurs (typed arrays, classe, objet, erreur) est dans `frontiere-wasm`. Ici, les étapes.

## Les étapes

Les chemins ci-dessous sont ceux de `main`. Dans la cible (atelier du 26/11), la logique va dans le module de son
métier ou de son moteur (`isard-map`, `isard-layers::<module>`, `isard-graphic-engine::<module>`), et les exports dans
`isard-bindings`, qui fait un `cdylib` par module chargé à part. Le reste des étapes ne change pas.

1. **La logique d'abord, hors de l'export** : dans `isard-engine` (`crates/engine/src/api.rs`, une méthode de `Map`),
   et le calcul dans `isard-core` ou `isard-scene`. Elle se teste en Rust sans navigateur.
2. **L'export, mince**, dans le `bindings.rs` du métier sous `crates/renderers/wgpu/src/` (par exemple
   `render/layers/vectors/bindings.rs`), dans un bloc `#[wasm_bindgen] impl Engine` :
   ```rust
   /// The vector tiles from `min_z` to `max_z` the view wants … (le doc dit quoi, unités, ordre)
   #[wasm_bindgen(js_name = vectorTilesInView)]
   pub fn vector_tiles_in_view(&self, min_z: u8, max_z: u8, reach: f64, previous: &[u32]) -> Vec<u32> {
       self.map.vector_tiles_in_view((min_z, max_z), reach, previous)
   }
   ```
   Le corps délègue : quelques lignes, pas de calcul. Le `js_name` est le nom Rust en camelCase, les mêmes mots.
3. **La doc** : chaque export documenté (le lint l'impose), avec `# Errors` s'il renvoie un `Result`.
4. **Construire** : `bun run build` refait le wasm et sa déclaration `packages/typescript/src/wasm/isard_webgpu.d.ts`.
5. **Les deux backends** : `bun run lint` passe clippy sur WebGPU et sur la feature `webgl`. Un export ne dépend pas de
   la feature, sauf exprès.
6. **S'il porte l'API publique** : le déclarer dans `crates/engine/src/public/` avec `engine = "<jsName>"`, puis
   `bun run api`. `wasm-facade check`, dans le lint, refuse un appel déclaré qui n'est pas exporté ou qui l'est deux
   fois.
7. **L'appeler côté TS** depuis la classe qui en a besoin, une fois par tuile ou par lot, jamais par feature.
8. **React Native** : si l'API publique change, reconstruire `packages/react-native`, puis `bun run test` complet avant
   de pousser.

## Erreurs fréquentes

- Le calcul écrit dans l'export : il n'est plus testable sans wasm, et le natif ne l'a pas.
- Un nouvel export à 18 arguments positionnels (`#[expect(clippy::too_many_arguments)]`) : grouper par notion
  (`frontiere-wasm`).
- Un export qui ne sert qu'au TS alors que le natif (`apps/native/src/app/target.rs`, `MapTarget`) en a besoin aussi :
  la méthode de `Map` sert aux deux, l'export n'est qu'une façade.
