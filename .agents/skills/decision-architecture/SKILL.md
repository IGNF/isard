---
name: decision-architecture
description: Poser une question d'architecture d'isard à l'équipe pour qu'elle tranche (atelier, réunion, tableau blanc, issue), puis consigner la décision et la reporter partout où elle compte. À utiliser quand un point de structure reste ouvert, avant de lister des questions pour un atelier ou une réunion, quand une notion n'a pas de place évidente, et quand l'utilisateur trouve des questions « trop techniques » ou ne voit pas quoi en faire.
---

# Poser une décision d'architecture

Une question d'atelier se lit par des développeurs, un chef de projet, un géodésien : elle dit **ce qu'on décide** et
**ce que ça change**, pas un détail d'implémentation.

## La forme d'une question

Chaque question a ces parties, dans cet ordre :

1. **La décision**, en une phrase en langage clair, sans nom de crate ni de bibliothèque si on peut s'en passer :
   « Qui décide de l'ordre du travail à chaque image ? », pas « frame loop owner : engine ou map ? ».
2. **Les options** (A, B, rarement C), chacune en une ligne, avec ce qu'elle implique concrètement.
3. **L'enjeu** : ce que le choix change pour la fluidité, la maintenance à dix ans, l'autonomie des métiers, la taille,
   le temps de développement (les principes du dépôt : `CONTRIBUTING.md`, `docs/architecture.md`).
4. **La proposition**, et pourquoi en une phrase.
5. **Ce qui tranche** si l'atelier ne peut pas : la mesure (laquelle, contre quoi), qui la fait, pour quand.

Avant d'écrire les options : **vérifier chaque fait** qu'elles avancent (dans le code avec `grep`, dans la doc de
l'outil) ; une option appuyée sur une propriété fausse fausse la décision. Regrouper les questions qui portent sur la
même chose (deux questions de nom → une). Ordonner : d'abord ce qui bloque le reste ou démarre bientôt, les noms à la
fin.

## Après la décision

1. La marquer tranchée (✓) avec sa réponse, là où la question est posée (tableau, note).
2. La reporter là où elle compte : la note de l'atelier (`.claude/notes/<date>-*.md`), puis, une fois confirmée par
   le mainteneur, `docs/contribute/domain.md` ou `docs/architecture.md` avec son pourquoi, et la table des directions
   de `.claude/CLAUDE.md`.
3. Repasser la revue (skill `revue-architecture`) sur tout ce que la décision touche : une décision contredit souvent
   une case ou une réponse écrite avant elle.
4. Une décision qui reste ouverte garde sa proposition visible (en gris sur un tableau) pour que chacun puisse y
   répondre ; la relire avant toute nouvelle modification.
