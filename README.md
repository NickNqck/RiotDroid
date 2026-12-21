# RiotDroid

RiotDroid affiche l'application Android **Riot Mobile** dans sa propre fenêtre sur Windows 11, sans BlueStacks. Ce n'est pas un émulateur : c'est un lanceur Rust qui pilote l'**émulateur Android officiel de Google** (SDK Android, accéléré par la Plateforme d'hyperviseur Windows) et affiche son écran, avec souris et clavier.

RiotDroid n'a **jamais besoin d'un compte Google** : l'émulateur n'a pas de Play Store, et Riot Mobile s'installe depuis un fichier que tu fournis. Tu peux y ouvrir **plusieurs comptes Riot**, chacun avec ses propres données.

RiotDroid ne contourne aucune détection d'émulateur ni vérification d'intégrité (Play Integrity). Si Riot Mobile refuse un jour de tourner dans un émulateur, RiotDroid ne cherchera pas à l'en empêcher.

## Prérequis

- Windows 11 x86_64.
- **Virtualisation SVM** (AMD) ou VT-x (Intel) activée dans le BIOS.
- Fonctionnalité Windows **Plateforme d'hyperviseur Windows** activée (Fonctionnalités Windows, puis redémarrage).
- **Java 17 ou plus** (requis par les outils du SDK Android).
- Environ 15 Go d'espace disque libre.

Pour vérifier tout cela, avec la marche à suivre en cas de problème :

```
riotdroid doctor
```

Tant que le SDK n'est pas installé, la vérification de l'hyperviseur est provisoire (indice fourni par Windows). Une fois l'émulateur installé, `riotdroid doctor` et `riotdroid setup` demandent à l'émulateur lui-même (`emulator -accel-check`) si l'accélération WHPX est utilisable, et s'arrêtent avec la marche à suivre sinon.

## Compiler

```
cargo build --release
```

L'exécutable est `target\release\riotdroid.exe`.

## Installation du SDK

```
riotdroid setup
```

Cette commande télécharge les outils du SDK Android, installe `platform-tools`, `emulator` et l'image système Android 34 **sans Play Store** (`google_apis`), puis crée l'appareil virtuel `riotdroid`. Les licences Google ne sont **jamais acceptées automatiquement** : tu les lis et tu réponds toi-même dans la console.

Tout est installé dans `%LOCALAPPDATA%\RiotDroid` (environ 10 Go). `riotdroid setup` est lancé automatiquement par la commande principale si le SDK ou l'appareil est absent.

## Utilisation

Double-clique sur `riotdroid.exe`, ou lance `riotdroid` (équivalent à `riotdroid run`). RiotDroid te demande d'abord quel compte ouvrir (voir [Comptes Riot](#comptes-riot)), puis démarre l'émulateur sans fenêtre, attend la fin du démarrage d'Android (jusqu'à 180 s), ouvre Riot Mobile et affiche l'écran.

Au double-clic (ou par un raccourci du bureau), la console reste ouverte à la fin (« Appuie sur Entrée pour fermer. ») pour que tu puisses lire un éventuel message d'erreur.

### Premier lancement

1. Installe Riot Mobile depuis un fichier (voir [Installer Riot Mobile](#installer-riot-mobile-sans-google)).
2. Lance `riotdroid` : sans compte, il demande le nom du premier compte, le crée, puis ouvre Riot Mobile. Connecte-toi à ton compte Riot dans la fenêtre.

Si Riot Mobile n'est pas installé, RiotDroid s'arrête avec : « Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`. »

### Commandes

| Commande | Effet |
| --- | --- |
| `riotdroid` ou `riotdroid run` | Menu des comptes, puis démarre tout et affiche Riot Mobile |
| `riotdroid --compte <nom>` | Ouvre directement ce compte, sans menu |
| `riotdroid comptes` | Liste les comptes |
| `riotdroid compte ajouter <nom>` | Ajoute un compte (et son raccourci) |
| `riotdroid compte supprimer <nom>` | Supprime un compte et toutes ses données |
| `riotdroid install <fichier>` | Installe Riot Mobile depuis un .apk, .xapk ou .apkm |
| `riotdroid doctor` | Diagnostic de la machine |
| `riotdroid setup` | Installe le SDK et crée l'appareil virtuel |
| `riotdroid shortcut` | Crée le raccourci RiotDroid (menu) sur le bureau |
| `riotdroid shortcut --compte <nom>` | Crée le raccourci d'un compte sur le bureau |
| `riotdroid start` | Démarre seulement l'émulateur |
| `riotdroid stop` | Arrête l'émulateur |

### Contrôles dans la fenêtre

- Clic gauche : toucher.
- Clic maintenu et déplacement : glisser.
- Molette : défilement.
- Clavier : saisie de texte.
- Échap : retour Android.

### Fermeture

Fermer la fenêtre éteint l'émulateur, mais seulement si RiotDroid l'a démarré lui-même. Un émulateur `riotdroid` déjà lancé (par `riotdroid start`) est réutilisé et laissé en marche.

Ctrl+C dans la console, ou la fermeture de la console, arrête aussi l'appareil virtuel `riotdroid` (et lui seul, jamais l'émulateur d'un autre programme), même s'il avait été démarré avant RiotDroid.

## Installer Riot Mobile (sans Google)

RiotDroid ne télécharge jamais Riot Mobile lui-même. Télécharge son fichier où tu veux (.apk, .xapk ou .apkm), puis :

```
riotdroid install "C:\Users\moi\Downloads\Riot Mobile.xapk"
```

- Un .apk simple est installé tel quel ; d'un .xapk ou d'un .apkm, RiotDroid installe tous les .apk qu'il contient (les autres fichiers, comme les .obb, sont ignorés avec un avertissement).
- Riot Mobile est installé une seule fois, pour **tous les comptes**. Pour une nouvelle version, relance `riotdroid install` avec le nouveau fichier : elle remplace l'ancienne pour tous les comptes, sans toucher à leurs données.
- Les .apkm chiffrés ne sont pas lisibles : prends alors un .apk ou un .xapk.
- Si le fichier installé n'est pas Riot Mobile, RiotDroid le dit.
- L'émulateur est démarré sans fenêtre si besoin, puis arrêté s'il ne tournait pas avant.

## Comptes Riot

Chaque compte Riot a ses propres données (données de l'appli, connexion, clés) : RiotDroid le range dans son propre utilisateur Android. Android et Riot Mobile sont communs à tous les comptes.

- **Menu** : `riotdroid` affiche les comptes numérotés ; tape un numéro pour l'ouvrir, ou `a` pour en ajouter un. Sans compte, il demande le nom du premier.
- **Directement** : `riotdroid --compte "Mon Smurf"` ouvre ce compte sans menu (majuscules et minuscules indifférentes). Un nom inconnu donne la liste des comptes.
- **Liste** : `riotdroid comptes`.
- **Ajout** : `riotdroid compte ajouter "Mon Smurf"`, ou `a` dans le menu.
- **Suppression** : `riotdroid compte supprimer "Mon Smurf"`. Pour confirmer, tape le nom exact du compte. **Irréversible** : toutes les données de ce compte dans l'émulateur sont effacées.

Nom d'un compte : 1 à 32 caractères, lettres (accents compris), chiffres, espace, `-` et `_`, sans espace au début ni à la fin. Deux comptes ne peuvent pas avoir le même nom, même avec des majuscules différentes.

La liste des comptes est dans `%APPDATA%\RiotDroid\comptes.toml`. Si ce fichier est abîmé, RiotDroid le nomme et s'arrête sans jamais l'écraser : corrige-le ou supprime-le.

Le titre de la fenêtre donne le compte ouvert : « RiotDroid — Mon Smurf ».

## Raccourcis du bureau

```
riotdroid shortcut
```

Crée le raccourci « RiotDroid » (avec son icône) sur ton bureau : il ouvre le menu des comptes. `riotdroid setup` le crée aussi à la fin de l'installation.

Chaque compte a aussi son raccourci, « RiotDroid - <nom> », qui ouvre ce compte directement (`riotdroid --compte "<nom>"`). Il est créé à l'ajout du compte et supprimé à sa suppression. Pour le recréer :

```
riotdroid shortcut --compte "Mon Smurf"
```

Si tu déplaces `riotdroid.exe`, relance `riotdroid shortcut` (et `riotdroid shortcut --compte <nom>` pour chaque compte).

## Depuis une ancienne version (image avec Play Store)

Les premières versions de RiotDroid utilisaient l'image Android avec Play Store, qui demande un compte Google. Au lancement (ou avec `riotdroid setup`), RiotDroid le détecte et demande :

> L'appareil virtuel utilise l'image avec Play Store, qui demande un compte Google. Il va être recréé sans Play Store : les données de l'émulateur seront effacées et l'ancienne image (~1,5 Go) supprimée. Continuer ? (o/N)

- `o` : l'émulateur est arrêté, l'image sans Play Store installée, l'appareil virtuel recréé et l'ancienne image supprimée. Installe ensuite Riot Mobile avec `riotdroid install <fichier>`, puis ajoute tes comptes.
- Toute autre réponse : rien n'est touché, et RiotDroid s'arrête. Relance `riotdroid setup` quand tu veux faire le remplacement.

## Limites des comptes

- **Un seul compte à la fois** : ouvrir un compte arrête les autres. Pas deux comptes affichés en même temps.
- **63 comptes** au plus.
- Les données d'un compte supprimé sont **perdues** : il faudra se reconnecter à Riot Mobile si tu recrées le compte.
- Un compte supprimé dans l'émulateur par un autre moyen que RiotDroid ne s'ouvre plus : RiotDroid explique comment le retirer (`riotdroid compte supprimer`) puis le recréer.

## Caméra = écran du PC

La caméra marche pour tous les comptes. Pour scanner un QR code (connexion au client Riot sur PC, par exemple), Riot Mobile utilise comme caméra l'image de ton écran principal.

1. Installe [OBS Studio](https://obsproject.com) à son emplacement par défaut. Ouvre OBS une fois après l'installation, puis ferme-le.
2. C'est tout : il n'y a rien à régler dans OBS. Au lancement, RiotDroid démarre OBS sur l'écran principal avec sa caméra virtuelle, la donne à l'émulateur, et ferme OBS quand tu fermes RiotDroid.

Ton OBS peut rester ouvert (pendant un stream, par exemple) : RiotDroid lance une instance à part, avec sa propre collection de scènes « RiotDroid » et son propre profil « RiotDroid ». Il ne touche ni à tes scènes ni à ton profil, et ton OBS se rouvrira ensuite sur ta collection et ton profil habituels.

Si OBS est installé ailleurs, indique son chemin dans `config.toml` :

```toml
obs_path = 'D:\Logiciels\obs-studio\bin\64bit\obs64.exe'
```

Pour ne pas utiliser la caméra :

```toml
camera = false
```

Sans OBS, ou si la caméra ne démarre pas, RiotDroid s'ouvre quand même, sans caméra, avec un message qui dit quoi faire. Si un émulateur `riotdroid` tournait déjà sans caméra, RiotDroid referme aussitôt son OBS : la caméra sera active au prochain démarrage (`riotdroid stop` puis relance).

### Limites connues

- Une seule caméra virtuelle OBS peut tourner à la fois : si ton OBS a déjà démarré sa propre caméra virtuelle, Riot Mobile verra son image. Arrête-la pendant le scan.
- Quand RiotDroid ferme son instance OBS, OBS peut afficher « confirmer la fermeture » ; elle est alors arrêtée de force après 15 s.
- Ne lance pas ton OBS pendant que RiotDroid tourne : les deux partagent le fichier de configuration d'OBS, et la collection de RiotDroid peut s'ouvrir dans ton OBS. Ouvre ton OBS avant RiotDroid, ou après l'avoir fermé.
- Fermer la fenêtre de la console (et non Ctrl+C) ne referme pas l'instance OBS de RiotDroid ni ne remet ta collection OBS : fermer avec Ctrl+C ou en fermant la fenêtre RiotDroid.

## Configuration

Fichier facultatif : `%APPDATA%\RiotDroid\config.toml`. Toutes les valeurs ont une valeur par défaut. Si l'image de l'écran apparaît à l'envers, ajoute :

```toml
flip_frames = true
```

L'émulateur utilise la carte graphique (`gpu = "host"` par défaut). Si l'écran reste noir, clignote ou si l'émulateur plante au démarrage (pilote graphique incompatible), passe au rendu logiciel, plus lent mais plus sûr :

```toml
gpu = "swiftshader_indirect"
```

## Désinstallation

1. Ferme RiotDroid (`riotdroid stop` si un émulateur tourne encore).
2. Supprime le dossier `%LOCALAPPDATA%\RiotDroid` (SDK, image système et appareil virtuel, avec les données de tous les comptes).
3. Supprime si présent `%APPDATA%\RiotDroid` (configuration et liste des comptes), `riotdroid.exe` et les raccourcis « RiotDroid » du bureau.
