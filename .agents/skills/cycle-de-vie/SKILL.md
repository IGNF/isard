---
name: cycle-de-vie
description: Comment un objet d'isard naît, recharge et meurt de la même façon que les autres — création, destruction, perte du GPU ou moteur recréé, changement de découpe ou de source — par un seul chemin d'invalidation au lieu d'un chemin spécial par cas. À utiliser en écrivant create/dispose/remove/relink d'une couche, en traitant la perte du contexte GPU, en ajoutant un cas où « tout doit être redemandé », et quand l'utilisateur demande pourquoi il existe recut, refresh ou un rechargement à part.
---

# Le cycle de vie

## Un seul chemin

Charger la première fois, recharger après la perte du GPU, et redécouper après un changement de style, c'est la même
opération : **le contenu en vue n'est plus valable, le chemin habituel le redemande.**

```
invalider (tout, ou les nodes concernés)  →  le traversal habituel voit des nodes vides  →  il les redemande
```

- Dans la cible, avec le `SpatialTree` (décision du 25/11) : `tree.invalidate_all()` ou `tree.invalidate(nodes)` remet
  l'état des nodes à « non chargé ». Il n'y a pas d'autre code de rechargement.
- Dans main, l'équivalent ad hoc est `recut` (`cartography/vectors.ts`) : il oublie les tuiles parquées, annule les
  requêtes et relance `update`. Il est appelé par trois chemins (moteur recréé, drapé, contour de fill). C'est le
  mécanisme à remplacer, pas à reprendre.

## Les événements, et ce qu'ils font

| Événement | Fait | Ne fait pas |
|---|---|---|
| création (`create(engine)`) | créer l'objet côté moteur, envoyer ses paramètres (sa copie, `parametres-lisibles`), invalider | garder une copie de la géométrie côté TS « pour la recréation » (mémoire doublée) |
| moteur recréé (perte du GPU, `map.ts` `gpuLost`/`restore`) | le même `create`, rien d'autre | un chemin de rechargement spécial |
| paramètre qui change la découpe | invalider | un appel à une fonction posée par la fabrique |
| paramètre qui ne change que le style | restyle des tuiles gardées | redécouper |
| retrait (`remove`) | annuler les requêtes, libérer le moteur, `free()` des objets wasm, retirer les écouteurs | laisser une requête en cours écrire dans une couche retirée |

## Règles

- **La destruction défait tout ce que la création a fait** : chaque `on(...)` a son `off`, chaque requête son `abort`,
  chaque objet wasm son `free()`. On l'écrit au même endroit que la création (`whenRemoved`, `stopWith`).
- **Rien d'optionnel dans le cycle de vie** : pas de `this.recut?.()`. Si la classe a besoin de redemander, elle a sa
  source au constructeur (`revue-classes`, contrôle 3).

## Signaux d'alerte

- Une deuxième fonction de chargement à côté de `update`.
- Un « dispose puis queueMicrotask(recut) ».
- Un écouteur ajouté sans son retrait dans le même bloc.
