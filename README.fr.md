<div align="center">

<img src="assets/icon/boothsoft.png" alt="Icône de BoothSoft" width="128">

# BoothSoft

### La borne photo libre qui travaille toute seule.

Les invités touchent l'écran, prennent la pose et repartent avec leur tirage 10×15.<br>
Sans cloud, sans abonnement, sans opérateur — sur un petit mini-PC.

<a href="https://github.com/Ryvexam/BoothSoft/releases/latest"><img alt="Dernière version" src="https://img.shields.io/github/v/release/Ryvexam/BoothSoft?style=for-the-badge&color=f0477d&label=version"></a>
<a href="LICENSE"><img alt="Licence : CPAL-1.0" src="https://img.shields.io/badge/licence-CPAL%201.0-2563eb?style=for-the-badge"></a>
<img alt="100 % Rust" src="https://img.shields.io/badge/100%25-Rust-b7410e?style=for-the-badge&logo=rust&logoColor=white">
<img alt="Hors ligne" src="https://img.shields.io/badge/fonctionne-hors%20ligne-16a34a?style=for-the-badge">
<img alt="En production" src="https://img.shields.io/badge/statut-en%20production-16a34a?style=for-the-badge">

<a href="https://github.com/Ryvexam/BoothSoft/actions/workflows/release.yml"><img alt="Version signée" src="https://img.shields.io/github/actions/workflow/status/Ryvexam/BoothSoft/release.yml?branch=main&label=version%20sign%C3%A9e&logo=github"></a>
<a href="https://github.com/Ryvexam/BoothSoft/actions/workflows/architecture.yml"><img alt="Architecture" src="https://img.shields.io/github/actions/workflow/status/Ryvexam/BoothSoft/architecture.yml?branch=main&label=architecture&logo=github"></a>
<img alt="Windows" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4?logo=windows&logoColor=white">
<img alt="macOS" src="https://img.shields.io/badge/macOS-compatible-111111?logo=apple&logoColor=white">
<img alt="Linux" src="https://img.shields.io/badge/Linux-X11%20%7C%20Wayland-f5b301?logo=linux&logoColor=black">
<img alt="CPU au repos" src="https://img.shields.io/badge/CPU%20au%20repos-0%20%25-16a34a">
<img alt="Télémétrie" src="https://img.shields.io/badge/t%C3%A9l%C3%A9m%C3%A9trie-aucune-64748b">

[English](README.md) · **Français**

[Pourquoi](#-pourquoi-boothsoft) · [Fonctionnalités](#-fonctionnalités) · [Captures](#%EF%B8%8F-captures-décran) · [Installer](#-installer) · [Compiler](#%EF%B8%8F-compiler-depuis-les-sources) · [Thèmes](#-thèmes) · [Architecture](#-architecture) · [Feuille de route](#-feuille-de-route) · [Contribuer](#-contribuer)

<br>

<img src="docs/media/demo.gif" alt="Démonstration : live, rafale de 5 photos, choix des tirages" width="760">

<sub>Thème livré « Party », caméra simulée intégrée · <a href="docs/media/demo.mp4">vidéo complète (36 s)</a></sub>

</div>

---

## 💡 Pourquoi BoothSoft

Les suites commerciales de photobooth sont complètes, mais elles demandent un
abonnement, un compte et une machine confortable. BoothSoft part de ce dont un loueur a
vraiment besoin : **une borne qu'on allume et qui tient seule toute une soirée**.

> [!NOTE]
> **En production.** BoothSoft fait tourner les bornes de location [Dôm'Booth](https://dombooth.com)
> lors de vrais mariages, anniversaires et soirées d'entreprise, sur des mini-PC Windows.

| | | |
| :--- | :--- | :--- |
| 🔌 **Hors ligne par conception**<br>Ni compte, ni cloud, ni port ouvert, ni télémétrie. | 🪶 **Ultra léger**<br>0 % de CPU au repos, environ 140 Mo de RAM, un seul exécutable natif. | 👆 **Pensé pour le doigt**<br>Grandes cibles, animations courtes au toucher, aucun clavier nulle part. |
| 🗓️ **Autonome**<br>Calendrier des événements, veille et réveil à l'approche, lancement au démarrage, gardien. | 🔄 **Mise à jour en un bouton**<br>Versions signées (Ed25519), retour arrière automatique si une version ne démarre pas. | 🦀 **100 % Rust**<br>Pas de moteur web, pas de langage de script, rien d'autre à installer. |

## ✨ Fonctionnalités

<table>
<tr><td width="50%" valign="top">

**Pour les invités**

- 📷 **Live** à 30 images/s, en miroir, qui montre exactement ce qui sera imprimé
- 🔲 **Contour du cadre** sur le live, pour que les invités sachent où se placer
- 🎨 **6 filtres en temps réel**, chacun en vignette animée
- ⚡ **Une photo ou rafale** (3 à 10 photos, une pose différente à chaque fois)
- 🧩 **Plusieurs photos sur un tirage** (en option) : 2 ou 4 photos, 1 grande + 3 vignettes, ou 2 bandes à découper
- 🖨️ **Choix des tirages** après une rafale, nombre d'exemplaires par photo
- 🖼️ **Cadres** paysage et portrait, un par événement ; la photo remplit toujours tout le tirage
- 🎥 **Livre d'or vidéo** (en option) : un petit message avec le son pour les mariés
- 🌍 **Français et anglais**, selon la langue de l'ordinateur

</td><td width="50%" valign="top">

**Pour l'exploitant**

- 🗓️ **Calendrier du mois** : chaque événement a ses jours, son dossier de photos et son quota de tirages
- 📁 **Un dossier par événement** : les originaux, les tirages encadrés dans `cadre/`, les vidéos dans `guestbook/`, prêts à remettre au client
- 🔁 **Synchronisation avec votre site** (en option) : réservations, tirages vendus et cadres
- 🛒 **Boutique en ligne** (en option) : les locations payées sur WooCommerce, PrestaShop ou
  Shopify arrivent dans le calendrier — [branchement](docs/specs/SHOP_ORDERS.md)
- 🧹 **Tri des photos** : parcourir les photos d'un événement et supprimer celles à ne pas garder ni envoyer
- 🖨️ **Imprimante auto-gérée** : état lu dans la file du système, papier restant, aide guidée
- 💾 **Copie sur clé USB** de chaque photo, en continu
- 📤 **Envoi de la galerie** (sur demande) : le ZIP d'un événement vers votre propre site, à la main
- 🔒 **Maintenance protégée par code**, entièrement tactile, aux couleurs du thème

</td></tr>
</table>

**Appareils photo** : webcams USB sur tous les systèmes, et **Canon EOS** en USB (live,
photos pleine résolution, mise au point, ISO, vitesse, ouverture et couleurs réglés depuis la borne) grâce au kit de Canon
chargé au lancement — voir [`docs/CANON.md`](docs/CANON.md). **Nikon** et **Sony Alpha** en USB sous Windows,
sans rien installer — voir [`docs/NIKON_SONY.md`](docs/NIKON_SONY.md). **Imprimantes** : les
modèles 10×15 à sublimation thermique DNP, Citizen, HiTi, Sinfonia et Mitsubishi sont reconnus tout seuls
(format du papier, alertes, guide de rechargement), et toute autre imprimante installée sur le système imprime aussi.

**Modèles, branchements et fonctions : [`COMPATIBILITY.md`](COMPATIBILITY.md).**

### Déroulé d'une séance

```mermaid
flowchart LR
    S(["Écran de veille"]) -- toucher ou présence --> L["Live + filtres"]
    L -- Une photo --> C1["Décompte"]
    L -- Rafale --> C2["Décompte"]
    C1 --> R["Revue et impression"]
    C2 --> B["N photos, N poses"] --> P["Choix des tirages"]
    R --> T(["Merci"])
    P --> T
    T -- 5 s --> L
    L -. inactivité .-> S
```

## 🖼️ Captures d'écran

Thème livré **Party**, caméra simulée.

| Écran de veille | Live et filtres en temps réel |
| :---: | :---: |
| <img src="docs/media/fr/01-welcome.png" width="420"> | <img src="docs/media/fr/03-filters.png" width="420"> |
| **Après une rafale : choix des tirages** | **Revue du tirage** |
| <img src="docs/media/fr/05-burst-picker.png" width="420"> | <img src="docs/media/fr/06-review.png" width="420"> |
| **Vue d'ensemble de la maintenance** | **Calendrier des événements** |
| <img src="docs/media/fr/09-maintenance.png" width="420"> | <img src="docs/media/fr/10-events.png" width="420"> |

<details>
<summary><b>Plus de captures</b></summary>

| Décompte | Nombre d'exemplaires | Merci |
| :---: | :---: | :---: |
| <img src="docs/media/fr/04-countdown.png" width="280"> | <img src="docs/media/fr/07-copies.png" width="280"> | <img src="docs/media/fr/08-thanks.png" width="280"> |

</details>

## 📦 Installer

1. Téléchargez le dernier **`boothsoft-windows-x86_64.zip`** dans les
   [versions publiées](https://github.com/Ryvexam/BoothSoft/releases/latest).
2. Décompressez-le où vous voulez (par exemple `C:\BoothSoft`) et lancez
   **`boothsoft-guard.exe`** : il ouvre BoothSoft en plein écran et le relance après un
   plantage ou un gel.
3. Touchez **5 fois le coin haut gauche** pour ouvrir la maintenance, choisissez un code
   à 6 chiffres, puis réglez l'appareil photo, l'imprimante et votre premier événement.

Ensuite, **Maintenance › Mettre à jour** télécharge la version signée suivante,
l'installe et redémarre. L'icône, les thèmes livrés et le programme arrivent ensemble à
chaque mise à jour.

Installer une borne Windows dédiée et verrouillée : [`docs/KIOSK_WINDOWS.md`](docs/KIOSK_WINDOWS.md).

## 🛠️ Compiler depuis les sources

Il faut [Rust](https://rustup.rs) (stable).

```sh
git clone https://github.com/Ryvexam/BoothSoft.git
cd BoothSoft

# Essayer tout de suite : sans caméra, en fenêtre
cargo run --release -- --demo --windowed

# Avec la caméra simulée (deux invités dessinés)
BOOTHSOFT_SYNTHETIC_CAMERA=guests cargo run --release -- --windowed

# Pour de vrai : plein écran, webcam, sous le gardien
cargo build --release && target/release/boothsoft-guard
```

<details>
<summary><b>Dépendances de compilation sous Linux</b></summary>

```sh
sudo apt install build-essential pkg-config nasm cmake libasound2-dev libudev-dev \
  libv4l-dev libclang-dev libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev
```

La liste exacte dépend de la distribution ; l'erreur de compilation nomme la bibliothèque manquante.

</details>

| Option | Effet |
| --- | --- |
| `--demo` | Sans caméra : une image de démonstration sert de photo |
| `--windowed` | Une fenêtre au lieu du plein écran |
| `--theme NOM` | Forcer un thème installé (`default`, `noel` ou le vôtre) |

## 🎨 Thèmes

Un thème est un simple dossier : un `config.toml` (nom, six couleurs, textes dans
chaque langue) et quelques PNG (logo, illustration d'accueil, cadres paysage et
portrait). Deux thèmes sont livrés :

| **Party** (`themes/default`) | **Noël** (`themes/noel`, par défaut sur une installation neuve) |
| :---: | :---: |
| <img src="docs/media/fr/01-welcome.png" width="420"> | <img src="docs/media/themes/noel-welcome.png" width="420"> |

Pour faire le vôtre, copiez un dossier et importez-le en ZIP depuis la maintenance, ou
déposez-le dans le dossier de données (`BoothSoft/themes/`). Votre marque n'a jamais
besoin d'être dans ce dépôt. Format : [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## 🧱 Architecture

```mermaid
flowchart LR
    CAM["Fil caméra<br/>webcam · Canon · Nikon · Sony"] -->|images| UI["Fil d'interface<br/>egui + shader OpenGL"]
    UI -->|photo| PH["Fil photo<br/>filtre · cadre · JPEG"]
    PH -->|tirage| PR["Fil d'impression<br/>file du système"]
    PH -->|fichiers| DISK[("sessions/<br/>un dossier par événement")]
    DISK -.->|copie| USB[("Clé USB")]
    DISK -.->|à la main, en option| WEB["Votre site"]
```

- Rien de lent sur le fil d'interface : décodage, encodage, disque et impression sont sur des fils de travail.
- Un écran statique ne se redessine jamais ; l'image de la caméra va directement dans une texture OpenGL.
- Les frontières entre composants et les invariants sont vérifiés en CI avec [AEL](https://ael.sh) (`.ael/`).

Détails : [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) ·
[`docs/GUEST_UI.md`](docs/GUEST_UI.md) (règles de rendu et toutes les mesures).

<details>
<summary><b>Performances</b> (pire cas : Linux 2 cœurs, sans puce graphique)</summary>

| Situation | CPU (un cœur = 100 %) | Mémoire |
| --- | --- | --- |
| Au repos, tout écran | **0 %** | ~140 Mo |
| Veille avec détection de présence | ~1 % | ~140 Mo |
| Live 30 images/s, scène fixe | ~19 % | ~140 Mo |
| Live 30 images/s, scène qui bouge | ~48 % | ~140 Mo |

Avec une puce graphique, le rendu quitte le CPU.

</details>

<details>
<summary><b>Où vont les photos</b></summary>

```
BoothSoft/
└── sessions/
    └── 2026-11-14-mariage-lea-hugo/      un dossier par événement
        ├── 20261114-203512-01.jpg        les photos originales (date, heure, numéro)
        ├── cadre/
        │   └── 20261114-203512-01.jpg    la même photo telle qu'imprimée, avec le cadre
        └── guestbook/                    les vidéos du livre d'or
```

</details>

## 🧭 Feuille de route

- [x] Live, filtres, une photo et rafale, choix des tirages
- [x] Calendrier des événements, dossiers, quotas et cadres par événement, synchronisation avec le site
- [x] Gardien, mode sans échec, mises à jour signées en un bouton avec retour arrière
- [x] Canon EOS, Nikon et Sony en USB, imprimante auto-gérée, copie sur clé USB
- [x] Livre d'or vidéo, français et anglais
- [x] Tri et suppression des photos depuis la maintenance
- [x] Contour du cadre sur le live, un dossier par événement
- [x] Locations payées sur WooCommerce, PrestaShop et Shopify dans le calendrier
- [x] Thème de Noël inclus, icône de l'appli livrée avec les mises à jour
- [ ] Éditeur de thème et fabrication de cadres intégrés
- [ ] Autres langues : espagnol, chinois

La liste complète et priorisée : [`docs/ROADMAP.md`](docs/ROADMAP.md) ·
ce qui a changé : [`CHANGELOG.md`](CHANGELOG.md).

## 🤝 Contribuer

Les contributions sont bienvenues : lisez [`CONTRIBUTING.md`](CONTRIBUTING.md) et le
[code de conduite](CODE_OF_CONDUCT.md). Les règles de la maison, en bref : tout en
Rust, 0 % de CPU au repos, rien de lent sur le fil d'interface, chaque texte visible dans
chaque langue, et chaque changement visible accompagné d'une mesure.
[`AGENTS.md`](AGENTS.md) donne toutes les règles, pour les humains comme pour les agents.

Une faille de sécurité ? Suivez [`SECURITY.md`](SECURITY.md).

## 📄 Licence

BoothSoft est publié sous la [Common Public Attribution License 1.0](LICENSE)
(CPAL-1.0, approuvée par l'OSI). Vous pouvez l'utiliser, le modifier, le vendre et le
redistribuer, à deux conditions :

- **Crédit visible.** Toute copie, tout fork ou produit construit sur BoothSoft affiche
  à l'écran, à chaque lancement, « BoothSoft, créé par Dôm'Booth — dombooth.com »
  (annexe B de la [`LICENSE`](LICENSE)).
- **Partage des modifications.** Les fichiers de BoothSoft modifiés que vous distribuez,
  ou faites tourner pour d'autres, restent sous CPAL-1.0 avec leurs sources. Votre propre
  code à part (un module caméra, un thème de marque) peut rester privé.

Les polices intégrées (Fraunces, DM Sans) sont sous licence SIL Open Font ; voir [`NOTICE`](NOTICE).

## 💚 Remerciements

Créé par [Dôm'Booth](https://dombooth.com). Construit avec
[egui](https://github.com/emilk/egui), [nokhwa](https://github.com/l1npengtul/nokhwa),
[mozjpeg](https://github.com/mozilla/mozjpeg) et
[fast_image_resize](https://github.com/Cykooz/fast_image_resize).
Icône et illustrations du thème de Noël générées avec la CLI Codex.

<div align="center"><sub>Si BoothSoft anime vos événements, une ⭐ aide les autres à le trouver.</sub></div>
