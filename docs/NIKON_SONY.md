# Nikon et Sony

BoothSoft pilote les Nikon et les Sony Alpha en USB **sans kit de fabricant et sans pilote à
installer** : il parle leur protocole (PTP, la norme des appareils photo, et ses ajouts propres
à chaque marque) à travers le pilote que Windows installe lui-même. Windows seulement.
Code : `src/ptp/`.

Pourquoi pas les kits de Nikon et de Sony : leur licence interdit de les redistribuer, donc de
les mettre dans ce dépôt. Les numéros d'opérations et de réglages viennent du projet libre
libgphoto2 ; le code est le nôtre.

## Brancher un Nikon

1. Menu de l'appareil : **USB sur MTP/PTP**, extinction automatique au plus long, Wi-Fi coupé.
2. Molette sur **M** (BoothSoft règle vitesse, ouverture et ISO) ou sur **P**.
3. Objectif sur **AF** pour régler la mise au point depuis la borne.
4. Alimentation secteur conseillée. Aucune carte mémoire nécessaire.
5. Maintenance › Prise de vue › Appareil photo › « Caméra utilisée » : choisir le Nikon.

BoothSoft passe les photos en JPEG et prend la plus petite taille d'au moins 2400 pixels de
large. En quittant, il rend la main à l'appareil, qui enregistre de nouveau sur sa carte.

## Brancher un Sony

1. Menu de l'appareil : **connexion USB sur « Commande à distance PC »** (*PC Remote*). Dans un
   autre mode, la borne le dit : « réglez la connexion USB sur Commande à distance PC ».
2. Molette sur **M** ou **P**, économie d'énergie au plus long.
3. Mise au point **manuelle (MF)** : le slider de la borne déplace alors l'objectif, et la photo
   part sans chercher le point.
4. Alimentation secteur conseillée. Aucune carte mémoire nécessaire.
5. Maintenance › Prise de vue › Appareil photo › « Caméra utilisée » : choisir le Sony.

Si le Sony n'apparaît pas : un logiciel (Zadig, kit de Sony) a pu remplacer le pilote de Windows
par WinUSB ou libusbK. Le désinstaller dans le Gestionnaire de périphériques et rebrancher.

## Ce qui est réglable depuis la borne

| | Nikon | Sony |
| --- | --- | --- |
| Live, et vraie photo prise par l'appareil | oui | oui |
| ISO (auto compris), vitesse, ouverture, mesure de la lumière, balance des blancs | oui | oui |
| Style d'image | oui | non |
| Luminosité (correction en P, A, S ; vitesse en M) | oui | oui |
| Slider de mise au point | oui (objectif sur AF) | oui (appareil sur MF) |
| Mise au point automatique avant la photo | oui | oui |
| Loupe | par l'appareil | par la borne |
| Veille : live coupé quand la borne dort | oui | non, le live d'un Sony tourne toujours |
| Livre d'or | images du live | images du live |

Une valeur que l'appareil refuse est signalée sur la page. Les valeurs choisies sont oubliées
quand on change de marque : chaque fabricant a ses propres codes.

## Essayer sans appareil

`BOOTHSOFT_SIMULATED_PTP=nikon` (ou `sony`, ou `nikon,sony`), sur tous les systèmes : des
appareils simulés (`src/ptp/sim.rs`) qui refusent ce qui est demandé dans le désordre. Choisir
ensuite l'appareil dans la maintenance. `BOOTHSOFT_PTP_SIZE=keep` garde la taille de photo de
l'appareil.

**À confirmer sur de vrais appareils** : tout ce qui précède n'a été exercé que sur ces
simulations. En premier : le live, une photo sans carte, puis le sens et la vitesse du slider.
