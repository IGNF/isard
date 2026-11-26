---
name: frontiere-worker
description: Comment le travail passe de la page aux workers d'isard et revient — protocole typé dans un seul fichier, buffers transférés, une tuile toujours au même worker, annulation, rien de lourd sur le thread principal — et, en natif, aux threads. À utiliser en ajoutant un message ou un job à un worker (basemap.worker.ts, decoder.worker.ts), en déplaçant un calcul entre la page et un worker, en écrivant une couche qui demande des tuiles, et quand l'utilisateur demande ce qui tourne dans un Web Worker.
---

# La frontière des workers

## Qui fait quoi

| Côté | Fait | Ne fait pas |
|---|---|---|
| page (thread principal) | décider quoi demander, envoyer, recevoir, uploader au moteur dans le budget du frame (`UPLOAD_MS`) | fetch d'une tuile, décodage, évaluation du style par feature, découpe, tessellation |
| worker | fetch, décodage, style par feature, découpe, tessellation (wasm), image Canvas 2D | toucher le moteur ou le DOM |
| pool (`map/workerpool.ts`, objet de la page) | créer les workers, router, suivre les réponses par `id`, annuler | calculer |

En natif (`apps/native`), des threads jouent le rôle des workers. Les fonctions de calcul sont les mêmes, celles des
crates purs : on n'en écrit pas une seconde version pour le natif.

## Règles

- **Un seul fichier de protocole par worker** : tous les messages typés dans `decoding/basemap/protocol.ts`, rien
  d'envoyé hors de ces types (`satisfies BasemapRequest`).
- **Transférer, ne pas copier** : chaque `ArrayBuffer` d'une réponse part dans la liste des transferts (voir
  `vectorBuffers` dans `workers/basemap.worker.ts`).
- **Une tuile source, toujours le même worker** (`workerIndex`) : son cache sert à toutes les sous-tuiles qui en
  dépendent.
- **Toute requête est annulable** : `AbortSignal` côté page, message `abort` côté worker, résultat ignoré s'il arrive
  après l'annulation.
- **Une réponse dit l'un de trois cas** : un résultat, `missing` (rien là), ou `error`. Jamais `undefined` muet.
- **Le worker ne garde que des données**, jamais d'état d'une couche : le style envoyé (`init`) est une copie, celle de
  la couche fait foi (`parametres-lisibles`).

## Signaux d'alerte

- Un `postMessage` sans `satisfies` du type de protocole.
- Un `TypedArray` dans une réponse sans son `.buffer` transféré.
- Un `decode`, `evaluate` ou `tessellate` importé dans un fichier de la page.
- Une boucle sur les features sur le thread principal (`perf-mesure` le voit en tâches longues).
- Le même calcul écrit en TS pour le worker et en Rust pour le natif (#536).
