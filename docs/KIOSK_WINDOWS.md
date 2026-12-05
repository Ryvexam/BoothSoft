# Borne Windows en mode kiosque

Une borne démarre directement sur BoothSoft, sans bureau ni barre des tâches, sans mot
de passe, et se relance seule après un plantage. Tout se fait avec des outils Windows
standard (Windows 10/11 Pro ou Famille), sans logiciel tiers.

## 1. Installer le programme

- Copier le dossier livré (`boothsoft.exe`, `boothsoft-guard.exe`, `boothsoft-doctor.exe`,
  `themes/`) dans `C:\BoothSoft`, ainsi que les bibliothèques éventuelles d'un kit
  constructeur (`docs/EXTENSIONS.md`).
- Donner au compte de la borne le droit **Modification** sur `C:\BoothSoft` : la mise à
  jour en un bouton remplace les fichiers du programme (`docs/specs/UPDATES.md`).

```powershell
icacls C:\BoothSoft /grant "Borne:(OI)(CI)M"
```

## 2. Compte dédié

Un compte **standard** (pas administrateur), par exemple `Borne`, sans mot de passe.
Le compte administrateur garde un bureau normal pour la maintenance du PC.

```powershell
New-LocalUser -Name Borne -NoPassword -UserMayNotChangePassword -AccountNeverExpires
Set-LocalUser -Name Borne -PasswordNeverExpires $true
```

Ouverture de session automatique : `Autologon` (Sysinternals, gratuit) ou les valeurs
`AutoAdminLogon=1`, `DefaultUserName=Borne` sous
`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon`.

## 3. BoothSoft à la place du bureau

Pour ce compte seulement, le « shell » Windows devient le gardien. Ouvrir une session
`Borne` une première fois, puis, toujours dans cette session :

```powershell
$k = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
New-Item $k -ErrorAction SilentlyContinue | Out-Null
Set-ItemProperty $k Shell 'C:\BoothSoft\boothsoft-guard.exe --on-close explorer.exe'
```

- Le gardien lance BoothSoft en plein écran et le relance après un plantage ou un gel.
- **Fermer BoothSoft depuis la maintenance** (code exigé) est une fermeture voulue :
  le gardien ne relance pas l'application, il lance `explorer.exe` et s'arrête. Le
  bureau Windows revient pour cette session ; la session suivante redémarre sur
  BoothSoft.
- Sans `--on-close`, une fermeture voulue laisse un écran noir (rien d'autre ne tourne) :
  `Ctrl+Alt+Suppr` permet alors de fermer la session.
- En plein écran, la fenêtre est créée sans bordure. Si Windows ignore la demande de
  plein écran (lancement comme shell, avant le bureau), BoothSoft la place lui-même sur
  tout l'écran (journal : `Full screen not applied`).

**Passer sur le compte administrateur** (maintenance du PC) : Maintenance → « Fermer
BoothSoft » → le bureau apparaît → menu Démarrer → icône du compte → *Changer
d'utilisateur* (la session de la borne reste ouverte) ou *Se déconnecter*, puis choisir
l'administrateur et son mot de passe. Avec un clavier : `Ctrl+Alt+Suppr` → *Changer
d'utilisateur*. Un redémarrage du PC revient toujours sur la borne (ouverture
automatique au démarrage seulement, pas après une déconnexion).

Pour annuler : supprimer la valeur `Shell` de ce compte (depuis l'administrateur :
charger `C:\Users\Borne\NTUSER.DAT` avec `reg load`).

## 4. Réglages Windows conseillés

Sous l'administrateur, valeurs de stratégie (registre `HKLM\SOFTWARE\Policies\…`) :

| Réglage | Pourquoi |
| --- | --- |
| `Microsoft\Windows\EdgeUI\AllowEdgeSwipe = 0` | Pas de glissement depuis les bords de l'écran tactile |
| `Microsoft\Windows\Explorer\DisableNotificationCenter = 1` | Pas de notification par-dessus l'écran invité |
| `Microsoft\Windows\WindowsUpdate\AU\NoAutoRebootWithLoggedOnUsers = 1` | Pas de redémarrage pendant un événement |
| `Microsoft\Windows\Windows Error Reporting\DontShowUI = 1` | Pas de fenêtre d'erreur : le gardien s'en occupe |
| `powercfg /change standby-timeout-ac 0`, `monitor-timeout-ac 0` | Ni veille ni écran éteint (BoothSoft gère sa propre veille) |

## 5. Appareil photo

Un reflex garde sa propre mise en veille : la désactiver dans le menu de l'appareil
(« Arrêt auto » / « Auto power off » → désactivé). BoothSoft le maintient aussi éveillé
par le fournisseur de caméra (`keep_alive`), mais le réglage de l'appareil reste le
plus sûr. Sur un boîtier alimenté par adaptateur secteur, la batterie ne compte pas.

La luminosité des photos se règle dans Maintenance → Caméra (en tiers de diaphragme).
Ce que le réglage commande dépend du fournisseur de caméra : correction d'exposition
quand l'appareil mesure lui-même, vitesse d'obturation quand il est en manuel ; s'il ne
peut pas s'appliquer, la raison s'affiche sous le réglage.
