# Copie de secours sur clé USB

> Statut : livré en 0.20.0. Code : `src/usb_backup.rs`, réglage dans Maintenance ›
> Événements › Photos & export.

## Ce que fait la borne

Réglage **« Copier sur la clé USB »** (désactivé par défaut). Quand il est coché **et**
qu'une clé (ou carte SD) est branchée, le fil `bs-usb-backup` recopie toutes les 10 s
les photos de la borne (`BoothSoft/sessions`, tous les événements, livre d'or compris)
dans `BoothSoft-backup/sessions` à la racine de la clé :

- seuls les fichiers nouveaux ou modifiés sont copiés ; rien n'est jamais effacé sur la clé ;
- une clé branchée en cours de soirée rattrape tout ce qui a été pris avant ;
- chaque fichier est écrit à côté puis renommé : une clé retirée en pleine copie ne
  laisse pas de photo à moitié écrite ;
- un fichier écrit il y a moins de 2 s attend le passage suivant (photo en cours
  d'enregistrement) ;
- la clé doit garder 50 Mo libres ; sinon elle est ignorée (« clé pleine »).

Sans clé, ou réglage décoché, le fil dort : aucun coût. La copie ne passe jamais par le
réseau.

## Où le voir

- Événements › Photos & export › « Copie de secours sur clé USB » : clé utilisée, « toutes les photos
  y sont » ou « copie en cours », nombre de fichiers copiés depuis le démarrage, erreur
  éventuelle (clé en lecture seule, pleine).
- Vue d'ensemble › Contrôles automatiques : voyant orange si le réglage est coché sans
  clé, ou en cas d'erreur.
- Journal : `USB backup: key …`, `USB backup: N file(s) copied`.

## Clés reconnues

Windows : lecteurs amovibles (`GetDriveTypeW` = amovible). Linux : `/media/<utilisateur>/…`
et `/run/media/<utilisateur>/…`. macOS : `/Volumes/…` (hors disque système, qui est un lien).
La première clé avec assez de place est utilisée.

Vérifié sous Linux (clé simulée : photo copiée au premier passage). À vérifier sur la
borne Windows avec une vraie clé.

## Photo supprimée en maintenance (0.31.0)

Une photo supprimée depuis Événements › Photos & export › « Photos » est aussi effacée de la clé
branchée (`BoothSoft-backup/sessions/<événement>/`, original et tirage dans `cadre/`), sur un
fil à part, au mieux : une clé débranchée à ce moment garde sa copie.

## Rangement par événement (0.35.0)

La clé a la même disposition que la borne : originaux dans le dossier de l'événement,
tirages dans `cadre/`, messages dans `guestbook/`. Une clé remplie par une version plus
ancienne (un dossier par séance) est rangée de la même façon quand elle est branchée, par
renommages : rien n'est recopié en double.
