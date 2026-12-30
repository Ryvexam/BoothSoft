# Extensions privées : garder chez soi ce qui ne peut pas être publié

BoothSoft est libre, mais deux choses ne peuvent pas vivre dans un dépôt public :

> **05/12/2026** : la prise en charge des Canon EOS est désormais dans le dépôt public
> (`src/canon/`, `docs/CANON.md`) ; les exemples Canon ci-dessous montrent comment
> l'extension a servi, et valent pour toute autre marque.

1. **Les kits des fabricants d'appareils photo** (par exemple le Canon EOS Digital SDK) :
   leur licence interdit de les redistribuer.
2. **La marque de l'exploitant** : son thème, son logo, ses cadres clients.

Ce document décrit comment un exploitant
ajoute ces éléments **sans modifier le dépôt public et sans rien y laisser fuiter**.

> **Statut.** Le thème privé (§ 2) et le point d'extension pour les caméras (§ 3,
> lot A1.0 de la feuille de route) fonctionnent tous les deux depuis le 01/12/2026.

## 1. Principe

Le dépôt public ne connaît **rien** du privé : aucune dépendance facultative vers un
chemin absent, aucune option de compilation qui casserait chez les autres. C'est le
dépôt privé qui dépend du dépôt public, jamais l'inverse.

```
┌─────────────────────────────┐        ┌──────────────────────────────────────┐
│ Dépôt public  boothsoft     │        │ Dépôt privé  (ex. ma-marque-borne)   │
│                             │        │                                      │
│  bibliothèque  boothsoft    │◀───────│  kiosk/   exécutable de la borne     │
│   · app::run(Extensions)    │ dépend │  canon/   liaison avec le kit Canon  │
│   · camera::FrameSource     │        │  vendor/  kit Canon (jamais publié)  │
│  exécutable    boothsoft    │        │  themes/  thème de la marque         │
│   (webcam, thème Party)     │        │                                      │
└─────────────────────────────┘        └──────────────────────────────────────┘
```

- Tout le monde peut compiler le dépôt public : il donne une borne complète en webcam,
  au thème Party.
- L'exploitant compile son dépôt privé : il obtient **la même borne**, plus sa caméra
  reflex et son thème.

## 2. Thème privé (fonctionne aujourd'hui)

Un thème d'utilisateur n'a pas besoin d'être dans le dépôt :

- déposez son dossier dans le dossier de données de l'application
  (`BoothSoft/themes/<identifiant>/`), ou importez son ZIP depuis la maintenance ;
- choisissez-le dans Maintenance → Thème.

Conservez la source du thème (logo, illustrations, `config.toml`) dans votre dépôt
privé, sous `themes/<identifiant>/`, et copiez-la sur chaque borne à l'installation.
Le fichier `.gitignore` du dépôt public ignore tout dossier de `themes/` autre que
`default`, pour éviter un envoi par erreur.

## 3. Caméra privée

### 3.1 Ce que le dépôt public offre

1. **L'application dans la bibliothèque** (`src/app.rs`), avec un seul point d'entrée :

   ```rust
   #[derive(Default)]
   pub struct Extensions {
       /// Sources de caméra supplémentaires, listées avant les webcams.
       pub cameras: Vec<Box<dyn camera::CameraProvider>>,
       /// Où « Mettre à jour » cherche les versions de cette construction
       /// (`docs/specs/UPDATES.md`). Par défaut : les versions officielles.
       pub update: update::Channel,
   }
   pub fn run(extensions: Extensions) -> eframe::Result;
   ```

   `src/main.rs` se réduit à `boothsoft::app::run(Extensions::default())`.

2. **Un contrat de fournisseur de caméra** (`src/camera.rs`) :

   ```rust
   pub trait CameraProvider: Send + Sync {
       /// Identifiant stable, enregistré dans les réglages (`camera_provider`).
       fn id(&self) -> &'static str;
       /// Appareils actuellement branchés. Appelé depuis le fil de recherche d'appareils.
       fn detect(&self) -> Vec<CameraDevice>;
       /// Ouvre l'appareil. Appelé depuis le fil caméra, qui fera ensuite tous les appels.
       fn open(&self, device: &CameraDevice) -> Result<Box<dyn FrameSource>, String>;
   }
   ```

   Une source (`FrameSource`) n'a qu'une méthode obligatoire, `read` ; les autres ont
   un comportement par défaut, celui d'une webcam :

   | Méthode | Rôle | Défaut (webcam) |
   | --- | --- | --- |
   | `read(buffer, rgba)` | Une image de visée | — |
   | `read_luma(buffer)` | Petite image grise pour détecter une présence en veille | `None` : une lecture complète |
   | `keep_jpeg`, `last_jpeg` | Octets JPEG de la dernière image (livre d'or vidéo) | rien |
   | `capture() -> Captured` | Prend la photo : `Captured::Rgb(image)` ou `Captured::Jpeg(fichier)`, le fichier de l'appareil, gardé tel quel comme original | une image du flux |
   | `set_video(video)` | Livre d'or choisi (`true`) ou quitté (`false`) : passer au format le plus fluide, puis revenir au format photo | rien |
   | `start_movie(message, done)`, `stop_movie()` | Filmer un message du livre d'or avec l'enregistreur de l'appareil ; `done` reçoit le fichier plus tard | « ne sait pas filmer » |
   | `set_idle(idle) -> bool` | Personne n'a besoin d'images (veille, maintenance depuis 60 s) : la source peut couper sa visée. Renvoie `true` si elle l'a fait : plus aucune lecture jusqu'à `set_idle(false)`, la borne se réveille alors au toucher seulement | `false` |
   | `keep_alive_interval()`, `keep_alive()` | Repousser la mise en veille de l'appareil, rafraîchir l'état | jamais |
   | `status() -> SourceStatus` | Modèle, alimentation (secteur / batterie %), taille des photos ; affiché dans Maintenance → Appareil photo | vide |
   | `set_brightness(tiers) -> Result` | Luminosité des photos en tiers de diaphragme (−9..=9) par rapport à la mesure de l'appareil, réglée dans Maintenance → Appareil photo et réappliquée à chaque connexion. `Err(raison)` est affichée sous le réglage (par exemple une molette en mode manuel) | `Err` sauf pour 0 |
   | `controls() -> Controls` | Réglages proposés par la page « Appareil photo » : valeurs acceptées maintenant (codes propres à la source, avec leur libellé), mode, objectif motorisé, loupe | vide |
   | `set_tuning(choix) -> Result` | Applique les valeurs choisies, à chaque changement et à chaque connexion ; un réglage absent revient à son défaut. Suivi de `set_brightness`. `Err` nomme ce qui est refusé | rien |
   | `drive_lens(pas) -> Result` | Déplace la mise au point : 1 à 3, négatif = plus près | `Err` |
   | `set_zoom(actif)` | Agrandit la visée pour juger la netteté (sinon la page agrandit l'image) | rien |

   `CameraDevice` porte `provider` (vide = webcam) ; les réglages enregistrent
   `camera_provider` avec `camera_index`. La reprise après débranchement (toutes les
   2 s puis 5 s) vaut pour toutes les sources.

3. **Aucune mention d'un fabricant** dans le code public : seulement le contrat
   ci-dessus et un test de non-régression (`a_provider_camera_goes_through_the_whole_camera_thread`).

### 3.2 Le dépôt privé

Le dossier `private/` à la racine du dépôt public est ignoré par Git (`.gitignore`) :
un exploitant peut y garder son dépôt privé (ou un simple dossier), avec la même
organisation que ci-dessous et `boothsoft = { path = "../.." }`.

```
ma-marque-borne/                    dépôt privé
├── Cargo.toml                      [workspace] members = ["kiosk", "canon"]
├── boothsoft/                      sous-module Git → dépôt public, à une version précise
├── canon/                          crate `boothsoft-canon`
│   ├── Cargo.toml                  dépend de `boothsoft = { path = "../boothsoft" }`
│   ├── build.rs                    lie le kit depuis ../vendor/edsdk
│   └── src/lib.rs                  liaison minimale + `pub fn provider() -> Box<dyn CameraProvider>`
├── kiosk/                          crate `ma-marque-kiosk` (l'exécutable installé sur les bornes)
│   └── src/main.rs
├── vendor/edsdk/                   kit Canon : en-têtes, bibliothèques (jamais publié)
└── themes/ma-marque/               thème de la marque
```

```rust
// kiosk/src/main.rs
fn main() -> eframe::Result {
    boothsoft::app::run(boothsoft::app::Extensions {
        cameras: vec![boothsoft_canon::provider()],
        // Son propre ZIP dans les versions publiées (sans les DLL du kit).
        update: boothsoft::update::Channel {
            asset: boothsoft::update::default_asset("ma-marque"),
            ..Default::default()
        },
    })
}
```

```sh
# Compilation de l'exécutable des bornes
cargo build --release -p ma-marque-kiosk
```

- Les bibliothèques du kit (`EDSDK.dll`, `EdsImage.dll` sous Windows) sont copiées à côté
  de l'exécutable **sur les bornes de l'exploitant uniquement**.
- Mise à jour de BoothSoft : avancer le sous-module, recompiler, tester.
- Si une évolution du contrat public casse la crate privée, c'est à la crate privée de
  s'adapter ; le dépôt public garde un test de non-régression du contrat (fournisseur
  d'exemple).

### 3.3 Règles pour ne rien laisser fuiter

| Règle | Comment |
| --- | --- |
| Aucun fichier du kit dans le dépôt public | `.gitignore` : `/vendor/`, `/private/` ; revue de chaque demande de fusion |
| Aucun nom de marque dans le code public | Recherche automatique du nom de la marque dans l'intégration continue du dépôt privé avant toute contribution |
| Travail au bon endroit | Tout ce qui est générique (contrat, veille, reprise après débranchement, mise à l'échelle des photos) va dans le dépôt public ; seul l'appel au kit reste privé |
| Historique | Vérifier l'historique Git avant la première publication : un fichier supprimé y reste visible |

## 4. Ce qui reste public même pour un reflex

Pour que la version libre progresse elle aussi, tout ce qui n'appelle pas le kit se
développe dans le dépôt public et profite aux webcams :

- photo en pleine résolution distincte de la visée (`capture`) ;
- original conservé tel que fourni par l'appareil, décodage à échelle réduite ;
- image au format 3:2 et mise en page de l'écran en conséquence ;
- reprise automatique après débranchement, veille de l'appareil, maintien en éveil ;
- page Caméra de la maintenance (état, batterie, taille de photo).

Les Nikon et les Sony sont dans le dépôt public depuis le 30/12/2026, sans kit
(`src/ptp/`, `docs/NIKON_SONY.md`).

Une alternative entièrement libre pour les reflex (libgphoto2, sous Linux et macOS)
pourra être ajoutée plus tard comme fournisseur **public**, sans rien changer au contrat.
