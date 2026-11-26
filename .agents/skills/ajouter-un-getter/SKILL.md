---
name: ajouter-un-getter
description: Les étapes pour exposer en lecture un paramètre d'un objet d'isard (style d'une couche, réglage de la carte, propriété d'un style MapLibre) — d'où lire, quoi rendre, comment le nommer, quand il est généré. À utiliser en ajoutant un getter ou une propriété en lecture, en complétant un setter qui n'a pas son pendant, et quand l'utilisateur veut voir les paramètres d'un objet sans le recréer.
---

# Ajouter un getter

Le pourquoi est dans `parametres-lisibles`.

## Les étapes

Dans la cible, le getter d'un membre public est généré (`getter` sur la déclaration Rust, `api-generee`) ; les étapes
ci-dessous valent pour ce qui est écrit à la main (code de `main` pas encore porté, couche hôte web), et disent ce que
le getter généré doit faire.

1. **Lire la copie de l'objet**, jamais le moteur. Si la valeur n'est gardée nulle part dans l'objet (une closure de
   la fabrique, `state.own` dans `cartography/vectortiles/vectors.ts`), commencer par la déplacer dans un champ privé
   de la classe.
2. **Rendre une copie figée** si la valeur est un objet ou un tableau :
   ```ts
   get style(): Readonly<FillStyle> {
     return Object.freeze({ ...this.#style });
   }
   ```
   Un nombre, une chaîne ou un booléen se rendent tels quels.
3. **Le nommer d'après son setter** :
   - une propriété `style` pour `setStyle` ;
   - `getX()` quand le setter est `setX(value)` et que wasm-facade génère la paire (`getMaxPitch`) ;
   - les paires de MapLibre quand on imite MapLibre (`getPaintProperty(layer, name)` pour `setPaintProperty`).
4. **S'il est déclaré en Rust**, ajouter `getter` à l'attribut `api(...)` du champ dans `crates/engine/src/public/`,
   puis `bun run api`. On ne l'écrit pas à la main.
5. **Le tester** : set, puis get rend la valeur donnée ; modifier l'objet rendu lève une erreur (figé) et ne change
   rien.

## Erreurs fréquentes

- Rendre `this.#style` lui-même : l'appelant le modifie et le moteur ne le sait pas.
- Rendre la valeur évaluée (`VectorLayer.layers`, des sous-couches converties pour le moteur) à la place de celle que
  l'utilisateur a donnée. Les deux peuvent exister, sous deux noms différents.
- Un getter qui appelle `this.map.engine.…`.
