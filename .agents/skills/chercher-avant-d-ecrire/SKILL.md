---
name: chercher-avant-d-ecrire
description: Ce qu'il faut chercher dans isard avant d'écrire une fonction, un type, une constante ou un module — l'implémentation existante en Rust et en TypeScript, sous d'autres noms, la règle écrite, la décision déjà prise — pour ne pas créer une seconde version. À utiliser avant d'écrire toute nouvelle fonction, tout nouveau type, toute nouvelle constante ou tout utilitaire, et quand on s'apprête à écrire un calcul qui « doit bien exister quelque part » (tuiles en vue, conversion Mercator, décodage, évaluation de style, clip).
---

# Chercher avant d'écrire

Un code généré sans regarder ce qui existe duplique. Dans isard, la même notion existe déjà souvent en deux ou trois
versions (le choix des tuiles : `select_lifted`, `tilesAround`, `tiles_around` ; le décodage MVT en TS et en Rust ;
`OVERZOOM_LEVEL` dans deux fichiers). Chaque nouvelle copie aggrave le problème.

## Où chercher, dans cet ordre

1. **Le code, dans les deux langages, par la notion et pas seulement par le nom** :
   ```sh
   grep -rniE "tiles.?around|in.?view|select" crates packages/typescript/src apps --include='*.rs' --include='*.ts'
   ```
   Chercher aussi les mots du domaine (Mercator, overzoom, clip, extent) et les constantes (la valeur `18`, `4096`).
2. **Les crates purs d'abord** (`crates/core`, `crates/geodesy`) : ce qui y est n'a pas à être réécrit en TS. On
   l'appelle par son module wasm.
3. **La doc et les règles** : `docs/contribute/domain.md` (section « By subject »), `docs/architecture.md`.
4. **Les décisions** : `.claude/notes/` (architecture cible, inventaire des crates), les issues citées dans
   `.claude/CLAUDE.md`.

## Ce qu'on en fait

| Trouvé | On fait |
|---|---|
| exactement ce qu'il faut | on l'appelle |
| presque (un paramètre de plus) | on étend celle-là, et ses appelants restent verts |
| deux versions qui existent déjà | on en garde une, on migre les appelants, on supprime l'autre (ou on le signale si ce n'est pas le sujet) |
| rien | on écrit, à la place que donne `placer-le-code`, et on dit dans le compte rendu ce qu'on a cherché |

## Signaux d'alerte

- Une fonction nouvelle dont le nom est proche d'une existante (`tilesNear` à côté de `tilesAround`).
- Un calcul de géométrie ou de projection écrit en TS alors qu'un crate pur le fait.
- Une constante dont la valeur apparaît déjà ailleurs.
