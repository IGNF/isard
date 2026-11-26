---
name: revue-architecture
description: Relire une proposition de structure d'isard (crates, modules, tableau ou note d'architecture) avant de la montrer ou de la reporter — chaque notion à un seul endroit, rien de technique dans le métier, chaque nom qui dit son contenu, chaque crate d'une seule nature, aucune dépendance vers le haut ni cycle, les faits vérifiés dans le code, les décisions déjà prises respectées. À utiliser avant de présenter ou de publier un découpage, après chaque modification d'un tableau ou d'une note d'architecture (pas seulement à la fin), et quand l'utilisateur dit qu'une notion apparaît deux fois ou que « c'est mélangé ».
---

# Revue d'une proposition d'architecture

À faire **après chaque modification**, pas une fois à la fin : une correction locale (déplacer une case, renommer un
module) casse souvent une autre case, une réponse déjà donnée ou un compte. Les critères de placement sont dans la
skill `placer-le-code` ; les décisions prises dans `docs/contribute/domain.md` et, pour la cible en cours, dans les notes
d'atelier de `.claude/notes/` quand elles existent.

## Procédure

1. **Lister chaque notion** de la proposition (une ligne par case, par module, par mot-clé dans une description :
   « temps », « collisions », « budgets », « soleil », « style »…) avec **tous** les endroits où elle apparaît.
2. **Passer la grille** sur cette liste :

   | Contrôle | Écart typique |
   |---|---|
   | Une notion, un seul endroit | « temps » dans map et dans data ; « budgets » dans streaming et dans time |
   | Même mot, même sens | « collisions » de la camera et des labels : renommer l'un |
   | Rien de technique au métier | rendu SDF, passe d'atmosphère, draping, particules dans un crate métier |
   | Rien de métier au technique | dates, lon/lat, formats de données, style MapLibre dans le moteur |
   | Un crate, une seule nature | types de données + calculs + services dans un même crate |
   | Donnée et traitement séparés | l'arbre et son traversal dans le même module |
   | Le nom dit le contenu | `utils`, `core`, `common`, ou un nom que le contenu a dépassé |
   | Dépendances vers le bas, sans cycle | le technique qui importe le métier pour une valeur |
   | Faits vérifiés dans le code | une brique marquée ✓ qui n'existe pas (`grep`), une propriété d'outil inventée |
   | Décisions respectées | une réponse déjà donnée que le changement contredit |
   | Comptes et titres à jour | « 9 crates » écrit quand il y en a 8 |

3. **Corriger tout ce qui découle** d'une correction : la case, les réponses déjà données qui la citent, les titres et
   comptes, la note de l'atelier, le tableau. Puis repasser la grille.

## Compte rendu

Le verdict d'abord (prête à montrer, ou non et pourquoi en une phrase), puis un tableau `case → écart → correction`,
puis la version corrigée. Une question qui ne se tranche pas par la grille devient une décision à poser (skill
`decision-architecture`), pas une correction silencieuse.
