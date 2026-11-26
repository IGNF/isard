---
name: ajouter-un-setter
description: Les étapes pour ajouter ou modifier un setter d'isard (setStyle, setX, setPaintProperty, une option réglable après création) sur une couche ou sur la carte — où le déclarer, quels fichiers toucher, dans quel ordre, quoi vérifier. À utiliser dès qu'on ajoute une méthode qui change un paramètre d'un objet existant, ou une option qu'on veut pouvoir changer sans recréer l'objet.
---

# Ajouter un setter

Le pourquoi est dans `parametres-lisibles`. Ici, les étapes.

## 1. Déclaré en Rust, ou écrit à la main ?

**Dans la cible, un setter public est toujours déclaré en Rust et généré** (`api-generee`). L'écriture à la main de la
section 2 n'est que pour le code de `main` pas encore porté, et pour la couche hôte web (DOM).

- **Un réglage de la carte, ou une couche que wasm-facade sait générer** (les couches de features, les réglages) : on
  le déclare dans `crates/engine/src/public/` avec ses attributs, puis `bun run api`. Exemple :
  `crates/engine/src/public/settings.rs`, champ `max_pitch` :
  `#[cfg_attr(isard_api, api(default = "70", store = "maxPitch", engine = "setMaxPitch", getter))]`.
  Le setter, le getter, l'option de création et les bindings (React, `<isard-map>`, Python) sont générés.
- **Sinon**, à la main dans la classe, comme ci-dessous. Si le pattern de wasm-facade est proche, étendre le pattern
  (`scripts/build/api/patterns.ts`) vaut mieux qu'un setter écrit à la main à côté de ses voisins générés.

## 2. Le setter écrit à la main, toujours dans cet ordre

```ts
setFacades(facades: boolean): void {
  this.#facades = facades;                          // 1. la copie de l'objet (son champ privé)
  this.map.engine.setFacades(this.id, facades);     // 2. le moteur (un seul appel, valeurs déjà prêtes)
  this.map.requestRender();                         // 3. un frame
  this.emit('change', { facades });                 // 4. l'événement (ajouter-un-evenement)
}
```

- Un paramètre qui ne change que le **style** : on restyle ce qui est gardé, rien n'est redemandé.
- Un paramètre qui change la **découpe** (le nombre de features d'une tuile) : on invalide (`cycle-de-vie`), sans
  chemin à part.
- Pas d'appel au moteur avant d'avoir un `id` : avant la création, la copie suffit, `create(engine)` l'enverra.

## 3. Les fichiers à toucher

| Quoi | Où |
|---|---|
| le setter et son champ | la classe |
| son getter | `ajouter-un-getter` |
| l'appel au moteur, s'il n'existe pas | `ajouter-un-export-wasm` |
| un test : le setter puis le getter rend la valeur ; le moteur a reçu l'appel | `packages/typescript/test/<métier>/` (`ecrire-un-test-unitaire`) |
| sa doc et l'entrée du CHANGELOG (`Added` ou `Changed`) | `documenter-une-api` |
| React Native, si l'API publique change | reconstruire `packages/react-native`, puis `bun run test` complet avant de pousser |

## Erreurs fréquentes

- Le setter oublie la copie : le getter et un `create` après la perte du GPU renvoient l'ancienne valeur.
- Le setter calcule (évalue une expression, parcourt des features) : ce calcul va dans une fonction pure, ou dans le
  worker.
- Un setter sans son getter.
