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

La version du kit doit connaître l'appareil : 13.10.20 ou plus récente pour l'EOS 250D,
13.17.0 pour le R100, 13.17.11 pour couvrir aussi le R50 et le R8 ([historique de
Canon](https://asia.canon/en/campaign/developerresources/camera/cap/edsdk-eos-digital-camera-sdk-release-note)).
Prendre la dernière version convient à tous. Sur un hybride sans interrupteur AF/MF sur
l'objectif, ce réglage est dans le menu de l'appareil.

## Ce que fait BoothSoft

- Live de l'appareil, photo en pleine résolution transférée à l'ordinateur (JPEG de
  l'appareil gardé tel quel comme original). Taille : `BOOTHSOFT_CANON_SIZE` = `S1`
  (défaut, 2976×1984), `M`, `L` ou `keep`.
- **Livre d'or vidéo** : les images de la visée, au rythme de l'appareil (29,97 img/s sur le
  2000D d'après Canon). Avec « Filmer avec l'appareil photo » (Maintenance › Prise de vue › Livre d'or,
  désactivé par défaut), l'appareil filme en plus chaque message lui-même : voir plus bas.
- **Page « Appareil photo »** (Maintenance) : aperçu en direct non inversé, et tout ce qui suit.
  Un changement part tout de suite dans l'appareil et se voit dans l'aperçu ; « Enregistrer »
  le garde (il est réappliqué à chaque connexion), « Annuler » remet les valeurs enregistrées.
- **Mise au point** : elle se fait **une fois**, depuis la borne, objectif sur **AF** : placer
  une personne à la place des invités, ouvrir la loupe, puis faire glisser le slider (« Plus
  près » / « Plus loin »). Le kit de Canon déplace l'objectif mais ne donne jamais sa position :
  le slider règle donc le sens et la vitesse (4 de chaque côté), et revient au centre quand on
  le lâche ; les boutons avancent d'un cran fin. La barre « Netteté » compare l'image au plus
  net vu depuis l'ouverture de la page. Le point n'est pas enregistré par BoothSoft : il reste
  dans l'objectif tant que personne n'y touche. Il n'est pas refait au déclenchement. On peut
  aussi le faire à la main, objectif sur **MF** : le slider ne peut alors rien déplacer.
- **Loupe** : l'appareil agrandit lui-même le centre du live (×5). La détection des visages
  l'interdit : BoothSoft passe en point unique le temps de la loupe, puis remet le mode d'avant.
- **Photo test** : une vraie photo, à voir en entier ou à 100 %, ni enregistrée ni imprimée.
  C'est elle qui montre le rendu exact (grain, couleurs, flou de bougé).
- **ISO, vitesse, ouverture, mesure de la lumière, balance des blancs, style d'image** : la page
  propose les valeurs que l'appareil accepte à cet instant. « Par défaut » rend la main à
  l'appareil (ou à la règle de BoothSoft en mode M, ci-dessous). La vitesse et l'ouverture
  demandent la molette sur **M** (ou Tv / Av pour l'une des deux).
- **Autofocus à chaque photo**, en option (Maintenance › Prise de vue › Appareil photo › « Mise au point automatique », désactivée par défaut) :
  autofocus live sur les visages (mode réglé sur l'appareil au premier autofocus seulement, jamais quand l'option est désactivée) lancé 2 s avant la photo, arrêté 1,5 s plus tard, photo
  prise sans refaire le point. Dans une salle sombre (ISO 1600 et plus), l'autofocus live du
  2000D cherche et peut laisser la photo floue : le garder désactivé.
  `BOOTHSOFT_CANON_AF=1` refait en plus le point au déclenchement (plus lent).
- **Netteté** : en salle sombre l'ISO monte (1250+) et le lissage anti-bruit de l'appareil
  adoucit les détails. Éclairer la scène et régler « Réduction du bruit en ISO élevé » sur
  *Faible* dans le menu de l'appareil.
- **Luminosité** (Maintenance › Prise de vue › Appareil photo, en tiers de diaphragme) :
  - molette sur **P, Tv ou Av** : correction d'exposition ;
  - molette sur **M**, vitesse et ouverture « Par défaut » : BoothSoft règle lui-même ouverture maximale, ISO auto et vitesse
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
rotation automatique désactivée, alimentation secteur conseillée, molette sur M, objectif
sur AF (mise au point depuis la borne).

## Filmer le livre d'or avec l'appareil

À préparer une fois :

1. Une **carte SD** dans l'appareil, non verrouillée, classe 6 ou plus rapide (conseil de Canon).
2. Dans le menu vidéo de l'appareil : **1920×1080** et enregistrement du son activé. Le système
   vidéo NTSC donne 30 img/s, PAL 25. En France, si un éclairage scintille à 30, prendre PAL.
3. Maintenance › Prise de vue › Livre d'or › « Filmer avec l'appareil photo », puis **un message d'essai** et
   une photo juste après. La même ligne affiche ensuite la vidéo reçue, ou la raison de l'échec.

Le son du `.mov` vient du micro de l'appareil ; la copie `.avi` garde celui du micro de la borne.

**À vérifier sur un vrai 2000D** (essayé seulement avec le faux kit) : que le film démarre sans
tourner la molette sur la position vidéo, que le live continue pendant le film, et qu'une photo
reste possible pendant la récupération d'une vidéo.
