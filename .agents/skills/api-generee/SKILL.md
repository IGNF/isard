---
name: api-generee
description: Ce qui, dans isard, se déclare en Rust et se génère (wasm-facade) — la façade TypeScript, React, le web component, Python, React Native, la référence — et ce qui reste écrit à la main, pour qu'aucun geste n'écrive à la main ce qui devrait être généré. À utiliser avant d'ajouter ou de changer une option, un setter, un getter, un événement, une classe ou une méthode publique, en concevant une classe du SDK, et quand l'utilisateur parle de génération, de façade, de wasm-facade ou de « ne maintenir que le Rust ».
---

# L'API générée depuis le Rust

L'équipe iTowns ne veut maintenir que le Rust. La cible : **tout `packages/` généré** à partir des déclarations Rust
(suivi dans l'issue #9 de IGNF/wasm-facade). Écrire à la main ce qui peut être déclaré ajoute du code à maintenir
dans deux langages.

## Ce qui se déclare (attributs `#[cfg_attr(isard_api, api(...))]`, lus par wasm-facade)

| Notion | Déclaration Rust | Généré |
|---|---|---|
| options d'une couche, leurs défauts | struct avec `api(layer)` / `api(default = "…")` | options TS, défauts, React, Python |
| réglage modifiable après création | champ avec `engine = "<jsName>"`, `store`, `getter` | setter, getter (la copie gardée dans la façade générée, `settings.<store>`), attribut de `<isard-map>`, méthode Python |
| événement | enum avec `api(events, host = "…")`, une variante par événement | `interface …Events`, `on(type, listener)` qui rend l'arrêt, `emit` protégé |
| rappel (callback) | paramètre `js_sys::Function` avec `callback = "(…) => …"` | le paramètre typé |
| appel au moteur | méthode `js_name` d'un bloc `#[wasm_bindgen] impl Engine` | sa signature dans `scripts/build/api.json`, vérifiée par `wasm-facade check` |

Référence complète des attributs : le README de wasm-facade (`~/dev/wasm-facade/README.md`, ou le paquet npm
`wasm-facade`). Configuration d'isard : `wasm-facade.toml`, plugins dans `scripts/build/api/targets/`. Les fichiers
générés (`*.api.ts`, `*.api.tsx`, `_map_api.py`) ne sont pas dans git ; `scripts/build/api.json`, le contrat, l'est.

## Ce qui reste écrit à la main

Seulement ce qui n'a pas d'équivalent en Rust : la couche hôte web.
- le DOM : markers, popups, contrôles, gestes et événements du pointeur ;
- l'hôte des workers (le pool, `postMessage`) : l'implémentation web du port `Tasks` ;
- le chargement des modules wasm (`engine-loader.ts`).

Cette couche reste mince et stable. Une règle de métier ou un calcul n'y vont jamais.

## Les étapes, pour tout geste public

1. Le déclarer en Rust, dans le module de son métier (`placer-le-code`).
2. Si un pattern de wasm-facade manque (le getter d'un style de couche, par exemple), **étendre le pattern** :
   `scripts/build/api/patterns.ts` pour isard, ou wasm-facade lui-même s'il s'agit d'un cas générique. On n'écrit pas
   ce seul membre à la main à côté des membres générés.
3. `bun run api` (ou `bun run build`), puis `bun run lint`, qui lance `wasm-facade check`.
4. Relire le TS généré comme un utilisateur le lirait : noms, doc, types.

## Signaux d'alerte

- Une classe publique du SDK écrite entièrement à la main, alors que ses options et ses réglages existent en Rust.
- Une doc écrite en TS pour un membre déclaré en Rust.
- Un fichier `*.api.ts` modifié à la main (il sera écrasé au prochain build).
