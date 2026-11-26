---
name: signaler-une-erreur
description: Comment isard distingue et signale ses échecs (absence normale, annulation, vraie erreur) en TypeScript, dans les workers et en Rust — quoi renvoyer, quoi lever, où le dire une seule fois, ce qu'on n'avale jamais en silence. À utiliser en écrivant un catch, un .catch(() => undefined), un throw, un Result, un console.warn, en traitant une réponse HTTP, et quand une erreur est « avalée » ou affichée plusieurs fois.
---

# Signaler une erreur

## Trois cas, trois formes

| Cas | TypeScript | Worker | Rust |
|---|---|---|---|
| **absence normale** (404 ou 204 sur une tuile, rien dans la zone) | `undefined` | réponse `missing` | `None` |
| **annulation** (vue changée, couche retirée) | `DOMException(…, 'AbortError')`, ignorée sans message | demande dans `aborted`, résultat non posté | — |
| **vraie erreur** (réseau, données malformées, GPU) | `throw new Error('isard: …')` ; HTTP : `httpError(url, status)` (`util/fetch.ts:6`) | réponse `error` | `Result<T, Error>` ; jamais `panic!` dans un crate pur (une tuile MVT malformée est une erreur : `crates/core/src/data/mvt.rs`) |

## Où la dire

- **Une seule fois, au plus haut** : un `console.warn('isard: …', error)` là où l'utilisateur peut agir. Exemple : le
  style qui ne charge pas est signalé une fois par `ready` (`cartography/vectortiles.ts`), et les tuiles et les labels
  échouent avec lui sans répéter le message.
- **Un `.catch(() => undefined)` n'est permis qu'avec un commentaire qui dit où l'erreur est déjà signalée** :
  `// Reported by the style's \`ready\``. Sans ce commentaire, c'est une erreur avalée.
- **À la frontière wasm** : un `Result` devient une exception JS. Côté TS, on l'attrape là où on peut décider (oublier
  la tuile et la redemander plus tard), pas plus bas.
- **Un message dit quoi et où** : l'URL, la tuile (`z/x/y`), la couche. Il commence par `isard:`.

## Après une erreur

- Une tuile qui échoue est oubliée et redemandée après une pause qui double (`TileRequests`, de 1 s à 30 s), pas en
  boucle.
- Un module wasm qui piège est marqué inutilisable, et le chemin de repli prend le relais (`tessellator` dans
  `decoding/basemap/geometry.ts`) : on le signale une fois.

## Erreurs fréquentes

- Traiter un 404 comme une erreur : l'écran se remplit d'avertissements pour des tuiles qui n'existent pas.
- Signaler une annulation.
- `unwrap()` sur une donnée venue du réseau.
