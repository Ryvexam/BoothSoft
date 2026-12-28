# Canon EOS

BoothSoft pilote les reflex et hybrides Canon EOS en USB par le kit officiel de Canon,
l'**EOS Digital SDK (EDSDK)**, chargé au lancement. Testé avec l'EOS 2000D (Windows).
Code : `src/canon/` (fil `bs-canon` : tous les appels au kit viennent du même fil, comme
Canon l'exige).

## Le kit n'est pas livré

`EDSDK.dll` et `EdsImage.dll` appartiennent à Canon : ils ne sont ni dans le dépôt ni dans
les versions publiées. L'exploitant les obtient par le programme développeur de Canon et
les copie **une fois** à côté de `boothsoft.exe` (version 64 bits, dossier `Dll` du kit).
Chemin différent : variable `BOOTHSOFT_EDSDK`. Sans eux, BoothSoft fonctionne avec les
webcams et le journal dit `Canon: kit not found`. La mise à jour en un bouton ne touche
jamais à ces fichiers.

## Ce que fait BoothSoft

- Live de l'appareil, photo en pleine résolution transférée à l'ordinateur (JPEG de
  l'appareil gardé tel quel comme original). Taille : `BOOTHSOFT_CANON_SIZE` = `S1`
  (défaut, 2976×1984), `M`, `L` ou `keep`.
- **Livre d'or vidéo** : les images de la visée, au rythme de l'appareil (29,97 img/s sur le
  2000D d'après Canon). Le 720p à 50/60 img/s du 2000D n'existe que dans ses propres films,
  enregistrés sur sa carte mémoire : BoothSoft ne les utilise pas.
- **Mise au point** : par défaut, celle réglée **une fois sur l'appareil** (objectif sur
  **MF** : faire le point sur une personne à la place des invités, puis passer en MF). En
  option (Maintenance › Caméra › « Mise au point automatique », désactivée par défaut) :
  autofocus live sur les visages (mode réglé sur l'appareil au premier autofocus seulement, jamais quand l'option est désactivée) lancé 2 s avant la photo, arrêté 1,5 s plus tard, photo
  prise sans refaire le point. Dans une salle sombre (ISO 1600 et plus), l'autofocus live du
  2000D cherche et peut laisser la photo floue : le garder désactivé.
  `BOOTHSOFT_CANON_AF=1` refait en plus le point au déclenchement (plus lent).
- **Netteté** : en salle sombre l'ISO monte (1250+) et le lissage anti-bruit de l'appareil
  adoucit les détails. Éclairer la scène et régler « Réduction du bruit en ISO élevé » sur
  *Faible* dans le menu de l'appareil.
- **Luminosité** (Maintenance › Caméra, en tiers de diaphragme) :
  - molette sur **P, Tv ou Av** : correction d'exposition ;
  - molette sur **M** : BoothSoft règle lui-même ouverture maximale, ISO auto et vitesse
    1/60 s décalée de la luminosité (+1 = 1/50 s, +3 = 1/30 s) ;
  - mode automatique (scène, A+) : non réglable, la raison s'affiche.
- **Veille** : l'appareil est maintenu éveillé toutes les 20 s, son arrêt automatique est
  coupé quand le modèle le permet ; le live est coupé quand la borne dort.
- Reconnexion automatique après une coupure (câble, batterie) : toutes les 2 s puis 5 s.
- En maintenance, l'appareil reste connecté (live en pause après une minute, maintenu
  éveillé). Un appareil **éteint** (interrupteur, ou son propre arrêt automatique) ne
  peut pas être rallumé par USB : il faut le rallumer à la main, et BoothSoft le
  reprend tout seul dans les 5 s. D'où le réglage « arrêt automatique : désactivé ».

## Réglages à faire une fois sur l'appareil

Qualité **JPEG** (pas RAW), **arrêt automatique désactivé** (le plus sûr), Wi-Fi désactivé,
rotation automatique désactivée, alimentation secteur conseillée, mise au point faite
une fois (objectif sur MF).
