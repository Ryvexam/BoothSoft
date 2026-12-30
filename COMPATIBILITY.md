# Compatibility · Compatibilité

What BoothSoft works with, and how. / Ce qui fonctionne avec BoothSoft, et comment.

## Cameras · Appareils photo

| Camera / Appareil | Connection / Branchement | System / Système |
| --- | --- | --- |
| **Canon EOS 2000D** (Rebel T7, 1500D) — used in production / utilisé en production | USB, Canon's kit / kit de Canon (EDSDK) | Windows, macOS |
| **Canon EOS 250D** (Rebel SL3) | USB, EDSDK 13.10.20 or later / ou plus récent | Windows, macOS |
| **Canon EOS R100, R50, R8** | USB, EDSDK 13.17.11 or later / ou plus récent | Windows, macOS |
| **Nikon Z50** | USB, nothing to install / rien à installer | Windows |
| **Sony A6700** | USB in “PC Remote” mode, nothing to install / USB en mode « Commande à distance PC », rien à installer | Windows |
| **USB webcams** (UVC), HDMI capture sticks / clés de capture HDMI | USB | Windows, macOS, Linux |

Other models of the same families use the same code: Canon EOS cameras listed by the installed
version of Canon's kit, Nikon cameras with live view over USB, Sony Alpha and ZV cameras with a
“PC Remote” USB mode. / Les autres modèles des mêmes familles passent par le même code : les
Canon EOS reconnus par la version installée du kit de Canon, les Nikon qui ont un live en USB,
les Sony Alpha et ZV qui ont le mode USB « Commande à distance PC ».

| Feature / Fonction | Canon | Nikon | Sony | Webcam |
| --- | --- | --- | --- | --- |
| Real photo by the camera, 2400 px wide or more / Vraie photo prise par l'appareil, 2400 pixels de large ou plus | ✓ | ✓ | ✓ | video image / image vidéo |
| ISO, speed, aperture, white balance / ISO, vitesse, ouverture, balance des blancs | ✓ | ✓ | ✓ | – |
| Focus slider / Slider de mise au point | ✓ | ✓ | ✓ | – |
| Video guest book / Livre d'or vidéo | ✓ | ✓ | ✓ | ✓ |
| Guest book filmed by the camera / Livre d'or filmé par l'appareil | ✓ | – | – | – |

Setup / Réglages : [Canon](docs/CANON.md) · [Nikon, Sony](docs/NIKON_SONY.md)

## Printers · Imprimantes

BoothSoft prints 4×6 in (10×15 cm) through the maker's driver installed on the computer. These
models are recognised by themselves: plain 4×6 paper asked for with each print, alerts read from
the driver, reloading shown step by step, prints per roll offered in maintenance. / BoothSoft
imprime en 10×15 par le pilote du fabricant installé sur l'ordinateur. Ces modèles sont reconnus
tout seuls : papier 10×15 demandé à chaque tirage, alertes lues auprès du pilote, rechargement
montré étape par étape, tirages par rouleau proposés en maintenance.

| Printer / Imprimante | 4×6 prints per roll / Tirages 10×15 par rouleau | Opens / S'ouvre |
| --- | --- | --- |
| **DNP QW410** — used in production / utilisée en production | 150 | top / dessus |
| **DNP DS-RX1HS** | 700 | front door / porte avant |
| **DNP DS620** | 400 | front drawer / tiroir avant |
| **Citizen CX-02** | 400 | front drawer / tiroir avant |
| **Citizen CY-02** | 700 | front door / porte avant |
| **Citizen CZ-01** | 150 | top / dessus |
| **HiTi P525L / P520L** | 500 | front door / porte avant |
| **Sinfonia CS2** | 300 | front drawer / tiroir avant |
| **Sinfonia S3** | 900 | front door / porte avant |
| **Mitsubishi CP-D70DW / D707DW** | 400 | front drawer / tiroir avant |
| **Mitsubishi CP-D90DW** | 400 | front door / porte avant |
| **Mitsubishi CP-M1** | see the box / voir la boîte | front drawer / tiroir avant |

Any other printer installed on the computer also prints, with the paper size set in its driver;
the reloading card is then the generic one. / Toute autre imprimante installée sur l'ordinateur
imprime aussi, au format réglé dans son pilote ; la carte de rechargement est alors générique.

Connection: USB, or the network when the driver offers it. / Branchement : USB, ou réseau quand le
pilote le propose. Details / Détails : [docs/specs/PRINTER_STATUS.md](docs/specs/PRINTER_STATUS.md)
