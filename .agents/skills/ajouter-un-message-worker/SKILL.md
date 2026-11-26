---
name: ajouter-un-message-worker
description: Les étapes pour ajouter un travail aux workers d'isard (un nouveau type de message ou de job dans basemap.worker.ts, decoder.worker.ts) — le type dans le protocole, le job, la réponse et ses transferts, l'appel par le pool côté page, l'annulation, le test. À utiliser quand une couche a besoin qu'un worker calcule quelque chose de nouveau, ou quand on déplace un calcul du thread principal vers un worker.
---

# Ajouter un message à un worker

Les règles sont dans `frontiere-worker`. Ici, les étapes, pour le worker des fonds de carte (`basemap`).

## Les étapes

Les étapes ci-dessous sont celles de `main`. Dans la cible (atelier du 26/11), un travail passe par le port `Tasks`
d'`isard-system` : un type de travail et des octets en entrée, des octets en sortie, avec le calcul en Rust dans le
module de son métier. Les workers du SDK n'en sont que l'implémentation web, les threads l'implémentation native : on
n'écrit plus de job de calcul en TypeScript.

1. **Le type de la demande** : une variante de `BasemapWork`, et celui de la réponse : une variante de `BasemapReply`,
   dans `packages/typescript/src/decoding/basemap/protocol.ts`. La doc dit ce que la demande contient et l'unité de
   chaque nombre.
2. **Le calcul**, dans le dossier `worker/` de son métier : `cartography/worker/`, `city/worker/`, `weather/worker/`.
   C'est une fonction `(r: Renderer, work: WorkOf<'monType'>) => Promise<…>`. Si le calcul existe en Rust dans un crate
   pur, on l'appelle par son module wasm au lieu de le réécrire en TS (#536).
3. **Le job** : une entrée dans la table `jobs` de `packages/typescript/src/workers/basemap.worker.ts`. Elle rend
   `[réponse, transferts]`, ou `undefined` pour « rien là » (réponse `missing`). Chaque `ArrayBuffer` de la réponse va
   dans les transferts.
4. **L'annulation** : avant un travail long ou après un `await`, le job regarde `aborted.has(work.id)` et rend
   `undefined`. Le résultat d'une demande annulée n'est pas posté comme un résultat.
5. **Côté page** : `pool.request(pool.worker(vz, vx, vy), work, owner, signal)` (`map/workerpool.ts:187`). On garde le
   même worker pour une même tuile source, avec un `AbortSignal` et un propriétaire (la couche), pour que sa destruction
   annule ses demandes.
6. **Le test** : `packages/typescript/test/workers/basemap.worker.test.ts` pour le message, et le test du calcul dans
   `test/<métier>/` (fonction pure, sans worker).
7. **Mesurer** : un nouveau travail sur le chemin des données se mesure contre main (`perf-mesure`).

## Erreurs fréquentes

- Le calcul fait sur la page « parce qu'il est petit » : sur des milliers de features, il devient une tâche longue.
- Un tableau renvoyé sans son `.buffer` dans les transferts : il est copié.
- Un état de couche gardé dans le worker : le worker ne garde que des données (tuiles décodées, copie du style).
