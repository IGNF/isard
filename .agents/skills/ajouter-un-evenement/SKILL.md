---
name: ajouter-un-evenement
description: Les étapes pour ajouter un événement d'isard (map.on('…'), un changement de paramètre d'une couche, un état de chargement) — son type, quand l'émettre, ce qu'il porte, le retrait de l'écouteur. À utiliser en ajoutant un this.emit, une clé de MapEvents, un événement sur une couche, ou quand une interface doit suivre un état sans l'interroger.
---

# Ajouter un événement

## Les étapes

Dans la cible, un événement public se déclare en Rust : un enum avec `api(events, host = "…")`, une variante par
événement. wasm-facade génère l'interface des événements, `on` et `emit` (`api-generee`). Les étapes ci-dessous valent
pour le code de `main` et la couche hôte web.

1. **Le déclarer dans le type des événements**, avec sa doc : pour la carte, `MapEvents`
   (`packages/typescript/src/types.ts:939`). La doc dit quand il part et à quelle fréquence (« at most once per frame »).
2. **L'émettre après que l'état est appliqué**, avec le nouvel état en lecture seule :
   ```ts
   this.emit('quality', { quality });   // map.ts, après avoir changé la qualité
   ```
3. **Utiliser l'émetteur typé qui existe** : `MapListeners` (`packages/typescript/src/map/events.ts:9`). Un écouteur
   qui lève une exception est signalé et n'arrête ni les autres ni le frame. Pour une couche, on réutilise cette forme
   plutôt que d'en écrire une autre (il en existe déjà une seconde, `Emitter`, dans `ui/overlay.ts` : à ne pas
   multiplier).
4. **`on` rend la fonction qui retire l'écouteur** : `const off = map.on('move', …)`. Tout `on` posé par une couche a
   son `off` dans `whenRemoved` ou `stopWith` (`cycle-de-vie`).
5. **Le tester** : l'action, puis l'écouteur a reçu l'état attendu ; après `off`, il ne reçoit plus rien.

## Fréquence

- Un événement par changement d'état, pas par frame, sauf ceux qui suivent le mouvement (`move`), au plus une fois par
  frame.
- Un événement coûteux à préparer ne se prépare que s'il est écouté (comme `hoverfeature`, qui ne pique que s'il y a un
  écouteur).

## Erreurs fréquentes

- Émettre avant d'avoir appliqué l'état : l'écouteur lit l'ancienne valeur.
- Porter l'objet interne mutable dans l'événement.
- Un écouteur ajouté par la bibliothèque sans son retrait.
