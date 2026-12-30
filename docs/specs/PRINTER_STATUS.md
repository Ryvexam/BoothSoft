# Imprimante auto-gérée : état, papier, guidage animé

> Statut : livré en 0.19.0 (chantiers Z3/Z4 de la feuille de route, en partie).
> Code : `src/printer_status.rs` (lecture de la file du système), `src/paper.rs`
> (compteur de papier), `src/kiosk/printing.rs` (réactions), `src/kiosk/printer_3d.rs`
> (imprimante 3D animée).

## Ce que la borne lit

Le fil `bs-printer-watch` lit la file d'impression de l'imprimante choisie toutes les
4 s (un appel système ; l'interface n'est réveillée que si quelque chose change) :

| État | D'où il vient (Windows) |
| --- | --- |
| Plus de papier | `PRINTER_STATUS_PAPER_OUT`, tirage `JOB_STATUS_PAPEROUT`, ou le pilote écrit « Paper end » |
| Ruban terminé | `PRINTER_STATUS_NO_TONER`, ou « Ribbon end » |
| Papier coincé | `PRINTER_STATUS_PAPER_JAM`, ou « jam » |
| Capot ou bac ouvert | `PRINTER_STATUS_DOOR_OPEN`, ou « Top door open », « Cover open », « No trash box », « No scrap box » |
| Mauvais rouleau ou ruban mal mis | « Ribbon mismatch », « Ribbon error », « Paper size setting error » : autre problème, le compteur de papier continue |
| Tête trop chaude | « Cooling head » : l'imprimante repart seule, aucune alerte |
| Éteinte / débranchée | `PRINTER_STATUS_OFFLINE`, `NOT_AVAILABLE`, attribut « travailler hors ligne » |
| File en pause | `PRINTER_STATUS_PAUSED` |
| Autre problème | bits d'erreur, avec les mots du pilote |

Les mots du pilote passent avant les bits génériques : une imprimante à sublimation dit
« Paper end » là où Windows ne dit que « erreur ». Sous Linux / macOS : `lpstat` (CUPS).
`boothsoft-doctor` affiche l'état de chaque imprimante.

## Ce que la borne fait seule

- **Tirages confirmés tout seuls** : un tirage qui a quitté la file sans erreur est
  imprimé (plus de « à vérifier » en maintenance). Un tirage jamais vu dans la file est
  confirmé après 3 min si l'imprimante n'est pas bloquée.
- **Imprimante bloquée** : les photos continuent ; les tirages demandés restent dans la
  file du système et sortent dès que l'imprimante repart. L'écran de remerciement dit
  « Votre photo sortira dès que l'imprimante sera prête ».
- **Carte de guidage** sur les écrans invités (accueil, live, aperçu, remerciement), en
  haut à gauche : ce qu'il faut faire, en mots simples. Pour le papier, le ruban, un
  bourrage ou un capot ouvert, une **imprimante en 3D animée** montre le geste, étape par
  étape (capot du dessus qui s'ouvre, ruban, bac à déchets, rouleau). Elle disparaît seule
  quand l'imprimante repart. Animation à 15 images/s, uniquement pendant l'alerte.
- **Papier restant** : réglage « Tirages par rouleau » (Impression ; écrit sur la boîte,
  rouleau et ruban vont ensemble ; 0 = non compté). Chaque tirage confirmé est compté.
  À 10 tirages ou moins : carte orange « Papier bientôt fini ». Le compteur repart à zéro
  tout seul quand l'imprimante repart après « plus de papier / ruban », ou avec le bouton
  « Rouleau changé ».

## Modèles reconnus

`src/printer_models.rs` liste les imprimantes photo courantes (tableau public :
`COMPATIBILITY.md`). Le modèle est reconnu au nom de la file, sinon au nom du pilote (file
renommée). Il sert à trois choses :

- **Papier 10×15** : si le pilote est resté sur un autre format (beaucoup démarrent en 9×13 ou
  15×20), la borne demande le 10×15 simple pour le tirage, sans toucher aux réglages de
  l'ordinateur (Windows : `DocumentPropertiesW` puis `CreateDCW` ; CUPS : `-o PageSize`). Jamais
  un format découpé en bandes ou à plusieurs images. Un pilote déjà en 10×15 est laissé tel
  quel, comme toute imprimante non reconnue. La coupe « 2 pouces » des pilotes DNP et Citizen
  est une option privée que la borne ne voit pas : la laisser désactivée.
- **Tirages par rouleau** : bouton « Mettre 700 (…) » en maintenance, jamais appliqué seul.
- **Animation** : Impression › Modèle d'imprimante, **Automatique** par défaut, sinon
  **Générique** ou un modèle précis. Trois façons de s'ouvrir : par le dessus (QW410, CZ-01),
  porte avant, tiroir avant.

Un modèle de plus = une ligne dans `printer_models::MODELS` et une dans `COMPATIBILITY.md`.

## Essais

`BOOTHSOFT_PRINTER_STATE=paper-out|ribbon-out|jam|open|offline` force la carte (captures,
démonstrations). Tests : `printer_status` (bits et mots → état), `paper` (compteur),
`printer_3d` (étapes, animation). À vérifier sur la vraie imprimante : éteindre,
ouvrir le capot, finir un rouleau.

Sans imprimante : files CUPS avec les descriptions Gutenprint de chaque modèle et une sortie
simulée ; côté Windows, le programme compilé pour Windows sous Wine imprime dans ces mêmes files.
Cela vérifie le papier choisi et la page remplie, pas le pilote du fabricant ni le tirage.
