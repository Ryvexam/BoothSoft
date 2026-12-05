# Mises à jour en un bouton

> Statut : livré en 0.18.0. Code : `src/update.rs` (logique, sans interface),
> `src/kiosk/admin/update_ui.rs` (carte de la maintenance).

## Ce que voit l'exploitant

Maintenance › Vue d'ensemble › carte **Mise à jour** :

1. « Rechercher une mise à jour » : la borne demande la dernière version publiée.
2. Si elle est plus récente : notes de version, puis « Mettre à jour vers X.Y.Z ».
3. Barre de progression du téléchargement, vérification, remplacement des fichiers,
   **redémarrage automatique** dans la nouvelle version (quelques secondes).

La borne ne cherche **jamais seule** : aucune connexion tant que personne n'appuie sur
le bouton, donc rien ne change pendant un événement. Quitter la maintenance arrête un
téléchargement en cours.

## Canal de publication

`update::Channel { repo, asset, public_key }`, passé par `Extensions::update`
(`docs/EXTENSIONS.md`). Par défaut : les versions publiques GitHub de
`Ryvexam/BoothSoft`, fichier `boothsoft-<os>-<arch>.zip`, clé officielle.

- Une version = une *release* GitHub dont le tag est `vX.Y.Z`. Les *pre-releases* et
  brouillons sont ignorés (API `releases/latest`).
- Chaque construction a son propre ZIP : un exécutable privé (par exemple avec un
  fournisseur de caméra) donne `asset: default_asset("ma-construction")` et ne reçoit
  que les ZIP de sa construction.
- À côté de chaque ZIP : `<zip>.sig`, la signature **Ed25519** du ZIP en hexadécimal
  (128 caractères). Un ZIP sans signature valide pour la clé compilée dans le programme
  est refusé : ni GitHub ni le réseau ne peuvent faire installer autre chose.

## Contenu d'un ZIP

Les fichiers à poser à côté de l'exécutable, à la racine du ZIP (sous-dossiers
autorisés, par exemple `themes/default/…`). Il doit contenir l'exécutable lui-même
sous son nom actuel. Ce qui n'est **pas** dans le ZIP reste tel quel sur la borne :
bibliothèques d'un kit constructeur (jamais redistribuées), thèmes privés, icône,
données. Chemins absolus, `..` et liens refusés ; 200 Mo au plus.

## Installation et retour arrière

1. Le ZIP est décompressé dans `BoothSoft/updates/staged-<version>`.
2. Chaque fichier en place est renommé `*.old` (Windows permet de renommer un
   exécutable en cours d'exécution), puis le nouveau prend sa place. Une erreur à
   mi-chemin remet tout comme avant.
3. `update-state.json` (à côté de l'exécutable) note la version et l'ancienne.
4. Redémarrage : sous `boothsoft-guard`, sortie avec le code 75 (le gardien relance
   aussitôt) ; sans gardien, la nouvelle version est lancée puis l'ancienne s'arrête.
5. **Période d'essai** : chaque démarrage compte. Après 3 minutes de marche normale, la
   version est confirmée et les `*.old` supprimés. Si elle n'a pas tenu 3 démarrages
   (plantage au lancement), le démarrage suivant remet les `*.old` et relance
   l'ancienne version. Tout est noté dans le journal du jour.

## Publier une version (mainteneur)

Automatique : une GitHub Action compile, signe et publie la release dès que le numéro de
version du `Cargo.toml` n'a pas encore sa release (secrets : la clé privée de signature
et un jeton qui peut écrire les releases). Une construction privée qui ajoute son ZIP
(par exemple avec un fournisseur de caméra) fait tourner la même Action depuis son propre
dépôt privé, qui récupère le dépôt public. Publication à la main, si besoin :

`scripts/release/publish.sh` : construit les ZIP Windows, les signe avec la clé privée
(jamais dans le dépôt), crée la release `vX.Y.Z` et y dépose ZIP et signatures.
Une construction privée publie de la même façon avec son propre nom de ZIP.

```sh
BOOTHSOFT_SIGNING_KEY=~/clefs/update-signing.pem GITHUB_TOKEN=… \
  scripts/release/publish.sh 0.18.0 dist/boothsoft-windows-x86_64.zip [autres ZIP…]
```

Signature à la main : `openssl pkeyutl -sign -rawin -inkey cle.pem -in f.zip | xxd -p | tr -d '\n' > f.zip.sig`.

## Sécurité

- Seule connexion sortante avec l'envoi des photos (`GALLERY_UPLOAD.md`), toujours
  déclenchée à la main, en HTTPS (rustls).
- Vérification de signature avant toute écriture dans le dossier du programme.
- Le compte de la borne doit pouvoir écrire dans le dossier du programme (droit
  « Modification » sur `C:\BoothSoft`, voir `docs/KIOSK_WINDOWS.md`).
