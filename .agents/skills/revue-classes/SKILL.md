---
name: revue-classes
description: Grille de cohérence d'isard au niveau de la classe et du module (TypeScript et Rust) — qui possède l'état, d'où viennent les dépendances, ce que la classe expose, comment elle traverse une frontière (wasm, worker), comment elle naît et meurt. À utiliser avant d'écrire ou de porter une classe, un struct ou un module dans la nouvelle base, après en avoir modifié un, dans la revue avant merge (avant-merge), et quand l'utilisateur dit qu'une classe « mélange », qu'un objet est construit « à moitié ailleurs » ou qu'on ne voit pas ses paramètres.
---

# Revue d'une classe

`placer-le-code` dit **où** va une notion (crate, module). Cette skill dit **comment** la classe qui la porte est faite,
pour que toutes les classes d'isard aient la même forme. Elle s'applique à une classe TS, un struct Rust avec son
`impl`, ou un module qui tient un état.

## Procédure

1. **Écrire la fiche de la classe** avant de juger (une ligne chacune, avec `fichier:ligne`) :
   - sa notion (une phrase ; si elle a besoin de « et », c'est deux classes) ;
   - son état : chaque champ, et qui l'écrit ;
   - ses dépendances : ce qu'elle reçoit, de qui, quand ;
   - ce qu'elle expose : méthodes publiques, getters, événements ;
   - ses frontières : appels au moteur wasm, messages aux workers ;
   - son cycle de vie : création, destruction, perte du GPU, changement de source.
2. **Passer la grille** ligne par ligne.
3. **Reprendre ce qui est repris de l'existant** : chaque élément « gardé tel quel » repasse la grille. Garder un
   mécanisme qu'une règle de la grille interdit est l'écart le plus fréquent.

## La grille

| # | Contrôle | Écart typique (exemples réels de main) | Skill détaillée |
|---|---|---|---|
| 1 | **Une notion par classe** | `VectorTiles` charge le style, pilote les workers, crée des rasters, et fabrique arbres, lampadaires, vent (`cartography/vectortiles.ts`) | `placer-le-code` |
| 2 | **L'état vit dans la classe qui le décrit** | le style modifié d'une `VectorLayer` gardé dans une closure de la fabrique (`state.own`, `cartography/vectortiles/vectors.ts`) | `parametres-lisibles` |
| 3 | **Les dépendances arrivent au constructeur, typées, obligatoires** | `restyle`, `recut`, `refresh`, `styled` : champs `@internal` optionnels posés après coup, appelés par `?.()` qui ne fait rien s'ils manquent (`cartography/vectors.ts`) | — |
| 4 | **Dépendances dans un seul sens** | une source qui reçoit la couche (`follow(layer)`) pendant que la couche reçoit la source : chacune connaît l'autre. La source donne des valeurs ou des événements, la couche les consomme | — |
| 5 | **Ce qui est réglable est lisible** | `setStyle` sans `style` lisible (`data/features.ts`), `setPaintProperty` sans `getPaintProperty` | `parametres-lisibles` |
| 6 | **Une frontière, une forme** | 18 arguments positionnels vers le moteur ; un objet JS bâti à la main sans type vérifié ; un calcul lourd sur le thread principal | `frontiere-wasm`, `frontiere-worker` |
| 7 | **Un seul chemin de (re)chargement** | perte du GPU, changement de découpe et premier chargement par trois chemins (`recut`, `refresh`, `update`) | `cycle-de-vie` |
| 8 | **Aucune règle de métier dans la classe d'affichage** | `isStreet`, `dashes`, `lineCap` évalués dans la couche ; ce sont des fonctions pures du style | `placer-le-code` |
| 9 | **Le nom dit le contenu** | `context`, `state`, `utils`, `Renderer` (une clé de style côté worker, pas un renderer) | `revue-architecture` |
| 9 bis | **Générée plutôt qu'écrite** | une classe publique du SDK écrite à la main alors que ses options, ses réglages et ses événements peuvent être déclarés en Rust | `api-generee` |
| 10 | **Même forme que ses sœurs** | deux couches de tuiles qui suivent la vue par deux mécanismes (`vectorTilesInView` et `tilesAround`) | — |

Le contrôle 3 n'a pas d'exception « interne » : un `@internal` posé de l'extérieur est une dépendance cachée comme une
autre.

## Compte rendu

D'abord le verdict, en une phrase : la classe est cohérente, ou non, et pourquoi. Ensuite la fiche, puis un tableau
`contrôle → écart (fichier:ligne) → correction`. Une correction qui change le découpage (une classe en deux, une notion
déplacée) repasse par `revue-architecture`. Une correction qui ne se tranche pas par la grille devient une décision à
poser (`decision-architecture`).

## Signaux d'alerte

- « On garde X tel quel » sans avoir passé X à la grille.
- Un `?.()` sur un champ de la classe elle-même.
- Une méthode publique qui modifie, sans getter qui relit.
- Une fabrique (`vectors(context, …)`) plus longue que la classe qu'elle fabrique.
- Un commentaire qui explique un contrat (« set by its `VectorTiles` ») : le contrat doit être un type.
- Un budget, un cache ou une file gardé dans la classe TS alors que le natif (`apps/native`) en a besoin aussi (la file
  d'upload sous `UPLOAD_MS`, les tuiles parquées) : il appartient au moteur, pour les deux.
- Un `emit` (« chaque setter émet `change` ») sans méthode `on` publique ni type d'événements dans la signature.
- Une interface qui cite un membre que son type ne déclare pas (« `followView` vient de la source » sans `followView`
  dans le type de la source).
