---
name: code-sobre
description: Les défauts typiques du code généré, à retirer avant de rendre un changement d'isard — abstractions sans second usage, options que personne n'a demandées, code mort, TODO, fonctions trop longues, commentaires qui paraphrasent, diff qui déborde de la tâche, style différent du code autour. À utiliser avant de rendre ou de commiter tout code écrit par un agent, en relisant un diff généré, et quand un changement paraît plus gros que la demande.
---

# Un code sobre

Le code se juge sur ce qu'il coûtera à maintenir pendant dix ans, pas sur sa complétude. Avant de rendre un
changement, retirer ce qui suit.

## Ce qu'on retire

| Défaut | Ce qu'il faut à la place |
|---|---|
| une interface, un trait ou une fabrique avec une seule implémentation | le type concret ; une interface n'existe que pour une frontière décidée (un port de systems, un backend de la RHI) ou un second usage réel |
| une option, un paramètre ou un cas que la demande n'a pas | rien ; on l'ajoutera quand quelqu'un en aura besoin |
| du code mort, commenté, ou « gardé au cas où » | supprimé ; git le garde |
| `TODO`, `FIXME`, contournement temporaire | fait maintenant, ou une issue ; rien dans le code |
| une fonction qui fait plusieurs choses (plus d'un écran, plusieurs niveaux d'abstraction) | une fonction par étape, chacune nommée par ce qu'elle fait |
| un commentaire qui paraphrase le code (« increments the counter ») | supprimé ; un commentaire dit le pourquoi, l'unité, le chiffre |
| un `catch` qui avale | `signaler-une-erreur` |
| un diff qui touche des fichiers hors de la tâche (reformatage, renommages au passage) | une autre PR, ou rien |
| un style différent du code autour (boucles là où le fichier utilise des méthodes de tableau, `let` là où il a `const`) | le style du fichier ; la convention du dépôt l'emporte sur l'habitude |
| un `as` ou un `unwrap()` pour faire taire le compilateur | un type guard, un `Result` traité |
| une vérification défensive (`?? []`, `if (!x) return`, `try` autour d'un code qui ne peut pas échouer) sur une valeur que le type garantit | rien : on fait confiance au type ; on vérifie seulement aux frontières (réseau, fichier, message d'un worker, entrée de l'utilisateur) |
| une ré-exportation (`export { x } from …`) pour garder un ancien chemin, ou un alias déprécié | les appelants mis à jour dans le même changement ; pas de shim |
| un mock de l'intérieur du code (une fonction, une classe d'isard) dans un test | un mock seulement aux frontières (réseau, horloge, GPU) ; l'intérieur se teste pour de vrai |

## La vérification finale

Relire le diff entier, ligne par ligne, en se demandant pour chaque ligne : « est-ce que la demande l'exige ? ». Ce
qui ne passe pas cette question sort du diff.

## Signaux d'alerte

- Le diff est deux fois plus long que ce que la demande laissait prévoir.
- Un mot comme `generic`, `flexible`, `extensible` ou `future` dans un commentaire ou un nom.
- Un nouveau fichier `utils`, `helpers` ou `common`.
