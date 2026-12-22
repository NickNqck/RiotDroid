# RiotDroid

RiotDroid affiche l'application Android **Riot Mobile** dans sa propre fenêtre sur Windows 11, sans BlueStacks. Ce n'est pas un émulateur : c'est un lanceur Rust qui pilote l'**émulateur Android officiel de Google** (SDK Android, accéléré par la Plateforme d'hyperviseur Windows) et affiche son écran, avec souris et clavier.

RiotDroid n'a **jamais besoin d'un compte Google** : l'émulateur n'a pas de Play Store, et Riot Mobile s'installe depuis un fichier que tu fournis. Tu peux y ouvrir **plusieurs comptes Riot**, chacun avec ses propres données.

RiotDroid n'est pas affilié à Riot Games et n'est ni approuvé ni soutenu par Riot Games.

RiotDroid ne contourne aucune détection d'émulateur ni vérification d'intégrité (Play Integrity). Si Riot Mobile refuse un jour de tourner dans un émulateur, RiotDroid ne cherchera pas à l'en empêcher.

## Installation

1. Télécharge `RiotDroid-Installateur.exe` depuis la [dernière version](https://github.com/NickNqck/RiotDroid/releases/latest).
2. **Avertissement de Windows :** les programmes de RiotDroid ne sont pas signés. Windows affiche « Windows a protégé votre ordinateur » : clique sur **Informations complémentaires**, puis **Exécuter quand même**. Le Contrôle intelligent des applications, s'il est activé, peut bloquer RiotDroid sans proposer ce choix.
3. Lance l'installateur. Il ne demande pas les droits administrateur et pose `riotdroid.exe` dans `%LOCALAPPDATA%\Programs\RiotDroid`, avec le raccourci « RiotDroid » du bureau, la commande `riotdroid` (dans les terminaux ouverts ensuite) et une entrée dans les **Applications installées** de Windows.
4. Sur la dernière page, laisse cochée « Préparer Android maintenant (environ 10 Go) ». Un terminal s'ouvre et s'occupe du reste (voir ci-dessous).

Installer par-dessus une version existante garde les comptes et les réglages, et remet les raccourcis des comptes sur le bon programme.

### Prérequis

- Windows 11 64 bits (processeur x64).
- **Virtualisation SVM** (AMD) ou VT-x (Intel) activée dans le BIOS. RiotDroid ne peut pas le faire à ta place : il t'explique quoi activer.
- Environ 15 Go d'espace disque libre et une connexion Internet.

### Préparation d'Android

C'est la commande `riotdroid setup`, lancée par l'installateur, ou automatiquement à l'ouverture de RiotDroid tant qu'Android ou l'appareil virtuel manque :

- **Java :** si le PC n'a pas de Java 17 ou plus récent, RiotDroid télécharge Java 21 (Temurin) dans son propre dossier, sans toucher au Java du PC.
- **Plateforme d'hyperviseur Windows :** si elle est désactivée, RiotDroid propose de l'activer (droits administrateur), puis te demande de redémarrer Windows. Ouvre RiotDroid après le redémarrage : la préparation reprend.
- **Android :** les outils du SDK, `platform-tools`, `emulator` et l'image système Android 34 **sans Play Store** (`google_apis`) sont téléchargés, puis l'appareil virtuel `riotdroid` est créé. Les licences Google ne sont **jamais acceptées automatiquement** : tu les lis et tu réponds toi-même.
- **Caméra :** la webcam « RiotDroid Camera » est proposée (`o/N`).
- **Riot Mobile :** une fenêtre Windows te fait choisir son fichier, que tu as téléchargé toi-même. RiotDroid ne le fournit pas.

Tout est rangé dans `%LOCALAPPDATA%\RiotDroid` (environ 10 Go).

Pour vérifier la machine, avec la marche à suivre en cas de problème :

```
riotdroid doctor
```

Tant que le SDK n'est pas installé, la vérification de l'hyperviseur est provisoire (indice fourni par Windows). Une fois l'émulateur installé, `riotdroid doctor` et `riotdroid setup` demandent à l'émulateur lui-même (`emulator -accel-check`) si l'accélération WHPX est utilisable.

### Tu utilisais `cargo install` ?

Ferme RiotDroid, lance l'installateur, puis retire l'ancienne copie :

```
cargo uninstall riotdroid
```

Les comptes, les réglages et Android sont au même endroit : rien n'est à refaire. Seule la copie posée par l'installateur se met à jour toute seule.

## Mises à jour

Quand tu ouvres RiotDroid et qu'une version plus récente existe, il demande :

> RiotDroid 1.1.0 est disponible (tu as la 1.0.0). L'installer maintenant ? (O/n)

- **Oui** (ou Entrée) : la nouvelle version est téléchargée, vérifiée et essayée, puis remplace l'ancienne, et RiotDroid s'ouvre.
- **Non** : cette version n'est plus proposée. Une ligne rappelle la commande `riotdroid maj`.

`riotdroid maj` (RiotDroid fermé) cherche et installe à tout moment, y compris une version refusée. Sans réseau, RiotDroid démarre normalement. Pour ne plus chercher au lancement, ajoute à `config.toml` (voir [Configuration](#configuration)) :

```toml
maj = false
```

**Les comptes ne risquent rien :** une mise à jour ne remplace que `riotdroid.exe`, jamais Android ni les données des comptes. `comptes.toml` et `config.toml` sont d'abord copiés dans `%APPDATA%\RiotDroid\sauvegardes\<ancienne version>`. La nouvelle version doit démarrer et lire la même liste de comptes, sinon elle est jetée et l'ancienne continue.

**Coupure de courant pendant une mise à jour :** si RiotDroid ne s'ouvre plus, relance `RiotDroid-Installateur.exe` (la dernière version). Tes comptes sont gardés.

## Utilisation

Ouvre le raccourci « RiotDroid » du bureau, ou lance `riotdroid` dans un terminal (équivalent à `riotdroid run`). RiotDroid te demande d'abord quel compte ouvrir (voir [Comptes Riot](#comptes-riot)), puis démarre l'émulateur sans fenêtre, attend la fin du démarrage d'Android (jusqu'à 180 s), ouvre Riot Mobile et affiche l'écran. L'émulateur démarre toujours à froid (sans instantané), avec ou sans caméra : le démarrage est plus long, mais un ancien instantané ne peut pas effacer les comptes et connexions créés depuis.

Au double-clic (ou par un raccourci du bureau), la console reste ouverte en cas d'erreur (« Appuie sur Entrée pour fermer. ») pour que tu puisses lire le message.

### Premier lancement

1. À la fin de la préparation d'Android, choisis le fichier Riot Mobile (ou plus tard : voir [Installer Riot Mobile](#installer-riot-mobile-sans-google)).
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
| `riotdroid maj` | Cherche et installe une mise à jour |
| `riotdroid --version` | Affiche la version |
| `riotdroid setup` | Prépare Java, l'hyperviseur, Android et l'appareil virtuel |
| `riotdroid camera installer` | Installe ou met à jour la webcam « RiotDroid Camera » (droits administrateur) |
| `riotdroid camera desinstaller` | Retire la webcam (droits administrateur) |
| `riotdroid shortcut` | Crée le raccourci RiotDroid (menu) sur le bureau |
| `riotdroid shortcut --compte <nom>` | Crée le raccourci d'un compte sur le bureau |
| `riotdroid start` | Démarre seulement l'émulateur |
| `riotdroid stop` | Arrête l'émulateur |

### Contrôles dans la fenêtre

- Clic gauche : toucher.
- Clic maintenu et déplacement : glisser.
- Molette : défilement.
- Clavier : saisie de texte.
- Ctrl+V (ou Maj+Inser) : coller du texte copié dans Windows, par exemple un mot de passe. Le texte est tapé dans le champ sélectionné, sans passer par le presse-papiers d'Android. Seuls les lettres sans accent, chiffres et symboles courants sont acceptés (2000 caractères au plus) : sinon rien n'est collé et le titre de la fenêtre dit pourquoi.
- Échap : retour Android.

### Fermeture

Fermer la fenêtre éteint l'émulateur, mais seulement si RiotDroid l'a démarré lui-même. Un émulateur `riotdroid` déjà lancé (par `riotdroid start`) est réutilisé et laissé en marche.

Ctrl+C dans la console arrête aussi l'appareil virtuel `riotdroid` (et lui seul, jamais l'émulateur d'un autre programme), même s'il avait été démarré avant RiotDroid.

Si tu fermes la console avec la croix, Windows peut couper RiotDroid avant la fin de l'arrêt et l'émulateur peut rester en marche : `riotdroid stop` l'arrête.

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

Crée le raccourci « RiotDroid » (avec son icône) sur ton bureau : il ouvre le menu des comptes. L'installateur et `riotdroid setup` le créent aussi.

Chaque compte a aussi son raccourci, « RiotDroid - <nom> », qui ouvre ce compte directement (`riotdroid --compte "<nom>"`). Il est créé à l'ajout du compte et supprimé à sa suppression. Pour le recréer :

```
riotdroid shortcut --compte "Mon Smurf"
```

Avec une copie compilée toi-même, si tu déplaces `riotdroid.exe`, relance `riotdroid shortcut` (et `riotdroid shortcut --compte <nom>` pour chaque compte).

## Depuis une ancienne version (image avec Play Store)

Les premières versions de RiotDroid utilisaient l'image Android avec Play Store, qui demande un compte Google. Au lancement (ou avec `riotdroid setup`), RiotDroid le détecte et demande :

> L'appareil virtuel utilise l'image avec Play Store, qui demande un compte Google. Il va être recréé sans Play Store : les données de l'émulateur seront effacées et l'ancienne image (~1,5 Go) supprimée. Continuer ? (o/N)

- `o` : l'émulateur est arrêté, l'image sans Play Store installée, l'appareil virtuel recréé et l'ancienne image supprimée. Installe ensuite Riot Mobile avec `riotdroid install <fichier>`, puis ajoute tes comptes.
- Toute autre réponse : rien n'est touché, et RiotDroid s'arrête. Relance `riotdroid setup` quand tu veux faire le remplacement.

## Limites des comptes

- **Un seul compte affiché à la fois** : il n'y a qu'un Android, et ouvrir un compte arrête les autres. Si RiotDroid est déjà ouvert, lancer un compte (son raccourci, ou `riotdroid` puis ton choix au menu) fait passer la fenêtre existante sur ce compte, sans redémarrer l'émulateur ni la caméra. Le nouveau terminal affiche « RiotDroid est déjà ouvert » ; il ne se ferme tout seul que s'il a été ouvert par un raccourci ou un double-clic. Pendant le changement, clics, clavier et collage sont ignorés ; s'il échoue, le titre dit pourquoi et relancer le compte réessaie.
- **63 comptes** au plus.
- Les données d'un compte supprimé sont **perdues** : il faudra se reconnecter à Riot Mobile si tu recrées le compte.
- Un compte supprimé dans l'émulateur par un autre moyen que RiotDroid ne s'ouvre plus : RiotDroid explique comment le retirer (`riotdroid compte supprimer`) puis le recréer.

## Caméra = écran du PC

Pour scanner un QR code (connexion au client Riot sur PC, par exemple), Riot Mobile utilise comme caméra la zone de ton écran **autour de la souris**, délimitée par un cadre vert. RiotDroid a sa propre webcam, « RiotDroid Camera », qui marche pour tous les comptes. Elle demande **Windows 11**.

### Installation

Une seule fois, RiotDroid fermé :

```
riotdroid camera installer
```

Windows demande les droits administrateur : la webcam est copiée dans `%ProgramFiles%\RiotDroid`. Quand `riotdroid setup` s'exécute, il la propose aussi à la fin (`o/N`). Tant que la caméra est activée (`camera`, voir [Réglages](#réglages)), `riotdroid doctor` dit si elle est installée et à jour. Si la webcam a changé avec une mise à jour, RiotDroid propose au lancement de la mettre à jour (droits administrateur).

### Utilisation

1. Lance RiotDroid comme d'habitude. Aucun cadre à l'écran pour l'instant.
2. Dans Riot Mobile, ouvre le scan : un cadre vert carré apparaît autour de la souris et la suit.
3. Pose la souris sur le QR code : ce qui est dans le cadre est ce que voit Riot Mobile. Quand il ferme la caméra, le cadre disparaît.

La zone fait 400 × 400 pixels réels. Près d'un bord, elle est décalée pour rester entière sur l'écran où se trouve la souris. Le cadre n'est pas dans l'image, laisse passer les clics, et le pointeur de la souris n'est pas filmé.

### Réglages

Dans `config.toml` (voir [Configuration](#configuration)), pour changer le côté de la zone (de 200 à 1000 ; une valeur hors limites est ramenée à la plus proche) :

```toml
camera_zone = 600
```

Pour ne pas utiliser la caméra :

```toml
camera = false
```

### Vie privée

- **Pas de cadre, pas de capture** : l'écran n'est filmé que pendant qu'une application utilise la webcam, et le cadre est alors affiché.
- La webcam n'existe que pendant que RiotDroid tourne avec la caméra. Pendant ce temps, **toute application de ta session** peut l'ouvrir, comme n'importe quelle webcam : le cadre apparaît alors aussi.
- L'image passe par le fichier `%ProgramData%\RiotDroid\camera\image.bin`, réservé à toi, aux administrateurs et à Windows (dont son service caméra). Il est effacé et supprimé à la fermeture.

### À savoir

- Si un émulateur `riotdroid` tournait déjà (lancé par `riotdroid start`, par exemple), il est réutilisé **sans la caméra** : elle sera active au prochain démarrage (`riotdroid stop` puis relance).
- Si Riot Mobile annonce une position inconnue et refuse la connexion, ferme complètement le client Riot et RiotDroid, rouvre-les et scanne un nouveau QR code. Cette position vient des serveurs de Riot, pas du GPS de l'émulateur.
- Si la webcam n'est pas installée ou ne démarre pas, RiotDroid s'ouvre quand même, sans caméra, avec un message `⚠` qui dit ce qui ne va pas.

### Pas encore essayé

L'installation, le cadre et la connexion au client Riot par QR code fonctionnent sur un vrai Windows 11. Reste à essayer :

- la position du cadre avec plusieurs écrans ou une mise à l'échelle (125 %, 150 %) ;
- la disparition du cadre et de la webcam à la fermeture (fenêtre, Ctrl+C, console) ;
- une autre webcam virtuelle active ;
- le refus de la demande de droits et le retrait de la webcam ;
- le changement de compte dans la fenêtre déjà ouverte.

### Tu avais utilisé la caméra avec OBS ?

RiotDroid ne se sert plus d'OBS. Si une ancienne version l'a utilisé, il reste dans OBS une collection de scènes et un profil nommés « RiotDroid » : supprime-les (menus **Collection de scènes** et **Profil** : sélectionne « RiotDroid », puis **Supprimer**). La ligne `obs_path` de `config.toml`, si tu l'avais ajoutée, est ignorée : tu peux l'effacer.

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

Dans Windows : **Paramètres**, **Applications**, **Applications installées**, **RiotDroid**, **Désinstaller**. Ferme RiotDroid avant.

Le programme, les raccourcis, la commande `riotdroid` et la webcam sont retirés (Windows demande les droits administrateur pour la webcam). Une question séparée propose d'effacer aussi Android et **tous les comptes** ; la réponse par défaut est **Non**, et dans ce cas une réinstallation retrouve tout.

Si tu avais choisi un autre dossier Android (`sdk_dir` dans `config.toml`), il n'est jamais effacé : supprime-le toi-même.

Avec une copie compilée toi-même : `riotdroid stop`, puis `riotdroid camera desinstaller` **avant** de supprimer `riotdroid.exe`, puis supprime les raccourcis et, si tu veux tout effacer, `%LOCALAPPDATA%\RiotDroid` et `%APPDATA%\RiotDroid`.

## Licence

RiotDroid est sous licence MIT : voir [LICENSE](LICENSE). Les programmes contiennent aussi des composants d'autres auteurs, dont les licences sont réunies dans [LICENCES-TIERCES.txt](LICENCES-TIERCES.txt) (écrit par `python3 tools/licences.py`, à relancer après tout changement de dépendance).

Riot Mobile, Android et Java gardent leurs propres licences et ne sont pas fournis avec RiotDroid.

## Compiler soi-même

Avec Rust 1.88 ou plus récent :

```
cargo build --release
```

L'exécutable est `target\release\riotdroid.exe`. Il ne se met pas à jour tout seul.

## Publier une version

1. Change `version` dans `Cargo.toml`, lance `cargo build` (qui met `Cargo.lock` à jour) et committe les deux fichiers.
2. Pousse et attends que la vérification (`.github/workflows/verifier.yml`) passe : n'étiquette jamais avant, la publication ne refait pas l'essai sous Wine.
3. Étiquette ce commit avec la même version, puis pousse l'étiquette :

```
git tag v1.1.0
git push origin v1.1.0
```

`.github/workflows/publier.yml` compile, construit l'installateur, l'essaie sur un vrai Windows, puis publie la version avec `RiotDroid-Installateur.exe`, `riotdroid.exe`, `version.toml` et `LICENCES-TIERCES.txt`. La version n'est visible qu'une fois complète, et les copies installées la proposent aussitôt. Le dépôt doit être public. Une version déjà publiée n'est jamais remplacée : pour corriger, publie un numéro plus haut.

Facultatif, mais conseillé : protège les étiquettes `v*` par une règle GitHub (**Settings**, **Rules**, **Rulesets**, **New tag ruleset**, motif `v*`, restreindre la création, la modification et la suppression), pour que toi seul puisses déclencher une publication. Dans la règle, ajoute **Repository admin** à la **Bypass list** (sinon tu ne peux plus pousser tes étiquettes) et mets **Enforcement status** sur **Active** (sinon la règle ne s'applique pas).

Le fichier `tests/fixtures/comptes-1.0.0.toml` ne change jamais : il vérifie que les comptes écrits par la 1.0.0 restent lisibles.
