---
name: parametres-lisibles
description: Comment un objet paramétrable d'isard (couche, carte, style, source) garde ses paramètres, les expose en lecture et signale qu'ils changent, sans recréer l'instance ni relire le moteur. À utiliser en écrivant ou en relisant un setter (setStyle, setPaintProperty, setX), en ajoutant une option à une couche ou à la carte, en déclarant une API dans crates/engine/src/public (wasm-facade), et quand l'utilisateur demande comment voir ou suivre les réglages d'un objet.
---

# Des paramètres lisibles

## Les quatre éléments, pour chaque objet paramétrable

1. **Une seule copie, dans l'objet lui-même** : un champ privé, ni une closure de la fabrique, ni une `Map` globale, ni
   le moteur.
2. **Un getter qui rend une copie figée** (étapes : `ajouter-un-getter`). Si on rendait l'objet interne, un
   `layer.style.color = …` le modifierait sans prévenir le moteur, et l'affichage ne suivrait pas.
3. **Un setter qui fait toujours la même chose, dans le même ordre** : la copie, l'appel au moteur, `requestRender()`,
   l'événement (étapes : `ajouter-un-setter`).
4. **Un événement de changement**, émis par chaque setter, que suivent une interface ou un binding (React,
   `<isard-map>`) (étapes : `ajouter-un-evenement`). Émettre suppose une méthode publique
   `on(type, listener): () => off` dans la signature de la classe, avec le type de ses événements : un événement émis
   que personne ne peut écouter n'existe pas.

Pour une API qui imite MapLibre, on garde ses noms par paire : `setPaintProperty` et `getPaintProperty`,
`setLayoutProperty` et `getLayoutProperty`, `setStyle` et `getStyle`.

## Ne jamais relire le moteur

Le moteur ne garde que des valeurs évaluées : des floats par feature, des sous-couches converties. Lire un paramètre en
appelant le moteur ferait une deuxième source de vérité, un aller-retour wasm, et rendrait une valeur qui n'est pas
celle que l'utilisateur a donnée. Le getter lit la copie de l'objet.

## Généré quand c'est déclaré en Rust

Une option déclarée dans `crates/engine/src/public/` (`#[cfg_attr(isard_api, api(...))]`) a son getter **généré** :
- `getter` sur le champ pour un réglage de la carte (patterns dans `scripts/build/api/patterns.ts`) ;
- pour un pattern qui ne sait pas encore écrire le getter ou l'événement, on étend le pattern plutôt que d'écrire le
  getter à la main à côté : une couche aurait sinon un getter écrit à la main pendant que sa voisine a le sien généré.

## Signaux d'alerte

- Un `protected style` ou `private options` sans getter public.
- Une méthode `setX` sans `getX` ni `x` en lecture.
- Un état de l'objet dans une closure de la fabrique (`state.own`, `cartography/vectortiles/vectors.ts`).
- Un getter qui appelle `this.map.engine.…`.
- Un getter qui rend `this.#style` lui-même.
