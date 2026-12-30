# Montage : plusieurs photos sur un tirage

Fait en 0.42.0. Option **désactivée par défaut** : Maintenance › Prise de vue › Séance photo ›
« Proposer le montage » (`collage_enabled`, `collage_layout`).

## Parcours des invités

Un mode « Montage ×N » s'ajoute au sélecteur du live. Un seul décompte, puis une photo toutes
les 3 secondes avec une consigne de pose et les secondes restantes. La borne assemble le
montage et l'affiche sur l'écran de revue habituel : Reprendre (refait toutes les photos),
Terminer, Imprimer (nombre d'exemplaires). Un montage imprimé compte pour **un** tirage.

Le live montre la partie de l'image gardée pour la photo en cours, qui dépend de sa case.

## Mises en page (`src/collage.rs`)

| Réglage | Photos | Tirage |
| --- | --- | --- |
| `two` | 2 | Côte à côte en paysage, l'une sous l'autre en portrait |
| `four` | 4 | 2 × 2, même taille (choix initial) |
| `thumbnails` | 4 | La première en grand, les trois autres en vignettes à droite (paysage) ou dessous (portrait) |
| `strips` | 3 | Deux bandes 5×15 identiques, pointillés de découpe au milieu, nom de l'événement en bas. Feuille toujours en portrait, sans cadre |

Les cases remplissent la zone transparente du cadre de l'événement, et le cadre est posé
par-dessus. Un cadre dont les décorations débordent sur cette zone cache donc un peu du bord
des photos. Sans cadre, ou avec un cadre ouvert jusqu'aux bords, une marge blanche entoure
les photos (l'imprimante rogne un peu les bords).

Le nom de l'événement par défaut d'une installation neuve (« Votre événement ») n'est pas imprimé.

## Stockage

Chaque photo est enregistrée comme les autres (original et version encadrée). Le montage
s'ajoute à la séance comme une photo de plus : même image dans `<événement>/` et dans
`cadre/`. Export, copie USB, envoi au site et suppression en maintenance le traitent donc
sans cas particulier.

## Pannes

- Une photo perdue : les autres sont répétées, le tirage n'a pas de case vide.
- Montage impossible (cadre ou disque) : l'écran de choix de la rafale s'ouvre, chaque photo
  reste imprimable seule.

## Pas encore vérifié

Le tirage sur une vraie imprimante, en particulier le centrage des bandes au moment de couper.
