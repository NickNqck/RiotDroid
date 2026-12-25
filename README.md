# RiotDroid

RiotDroid affiche l'application Android **Riot Mobile** dans sa propre fenêtre sur Windows 11, sans BlueStacks. Ce n'est pas un émulateur : c'est un lanceur Rust qui pilote l'**émulateur Android officiel de Google** (SDK Android, accéléré par la Plateforme d'hyperviseur Windows) et affiche son écran, avec souris et clavier.

RiotDroid n'a **jamais besoin d'un compte Google** : l'émulateur n'a pas de Play Store, et Riot Mobile s'installe depuis un fichier que tu fournis. Tu peux y ouvrir **plusieurs comptes Riot**, chacun avec ses propres données.

RiotDroid n'est pas affilié à Riot Games et n'est ni approuvé ni soutenu par Riot Games.

RiotDroid ne contourne aucune détection d'émulateur ni vérification d'intégrité (Play Integrity). Si Riot Mobile refuse un jour de tourner dans un émulateur, RiotDroid ne cherchera pas à l'en empêcher.

## Installation

1. Télécharge `RiotDroid-Installateur.exe` depuis la [dernière version](https://github.com/NickNqck/RiotDroid/releases/latest).
2. **Avertissement de Windows :** les programmes de RiotDroid ne sont pas signés. Windows affiche « Windows a protégé votre ordinateur » : clique sur **Informations complémentaires**, puis **Exécuter quand même**. Le Contrôle intelligent des applications, s'il est activé, peut bloquer RiotDroid sans proposer ce choix.
3. Lance l'installateur. Il ne demande pas les droits administrateur et pose `riotdroid.exe` et `riotdroidw.exe` (la fenêtre des comptes) dans `%LOCALAPPDATA%\Programs\RiotDroid`, avec « RiotDroid » et « Désinstaller RiotDroid » dans le menu Démarrer, la commande `riotdroid` (dans les terminaux ouverts ensuite) et une entrée dans les **Applications installées** de Windows. La case « Créer un raccourci sur le bureau », cochée par défaut, ajoute aussi « RiotDroid » sur le bureau.
4. Sur la dernière page, laisse cochée « Ouvrir RiotDroid ». La fenêtre des comptes s'ouvre et te propose « Préparer Android » (voir ci-dessous).

Installer par-dessus une version existante (RiotDroid fermé, fenêtre des comptes comprise) garde les comptes et les réglages, et remet les raccourcis des comptes sur le bon programme.

### Prérequis

- Windows 11 64 bits (processeur x64).
- **Virtualisation SVM** (AMD) ou VT-x (Intel) activée dans le BIOS. RiotDroid ne peut pas le faire à ta place : il t'explique quoi activer.
- Environ 15 Go d'espace disque libre et une connexion Internet.

### Préparation d'Android

Tant qu'Android ou l'appareil virtuel manque, la fenêtre des comptes affiche à la place de la liste un bouton « Préparer Android ». Il ouvre une fenêtre noire, dans laquelle tu lis et tu réponds ; la liste apparaît quand c'est fini. Dans un terminal, c'est la commande `riotdroid setup`, lancée aussi automatiquement par `riotdroid` :

- **Java :** si le PC n'a pas de Java 17 ou plus récent, RiotDroid télécharge Java 21 (Temurin) dans son propre dossier, sans toucher au Java du PC.
- **Plateforme d'hyperviseur Windows :** si elle est désactivée, RiotDroid propose de l'activer (droits administrateur), puis te demande de redémarrer Windows. Après le redémarrage, ouvre RiotDroid et clique de nouveau sur « Préparer Android » : la préparation reprend.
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

Quand tu ouvres la fenêtre des comptes et qu'une version plus récente existe, un bandeau l'annonce en haut : « RiotDroid 1.1.0 est disponible ».

- **Mettre à jour** : la nouvelle version est téléchargée, vérifiée et essayée, puis remplace l'ancienne, et la fenêtre des comptes se rouvre toute seule. Riot Mobile doit être fermé.
- **Plus tard** : le bandeau ne revient plus pour cette version. La ligne « 1.0.0 → 1.1.0 » reste cliquable en bas de la fenêtre.

Avec la commande `riotdroid` dans un terminal, c'est une question :

> RiotDroid 1.1.0 est disponible (tu as la 1.0.0). L'installer maintenant ? (O/n)

- **Oui** (ou Entrée) : la nouvelle version est téléchargée, vérifiée et essayée, puis remplace l'ancienne, et RiotDroid s'ouvre.
- **Non** : cette version n'est plus proposée. Une ligne rappelle la commande `riotdroid maj`.

`riotdroid maj` (RiotDroid fermé, fenêtre des comptes comprise) cherche et installe à tout moment, y compris une version refusée. Sans réseau, RiotDroid démarre normalement. Pour ne plus chercher à l'ouverture, ajoute à `config.toml` (voir [Configuration](#configuration)) :

```toml
maj = false
```

**Les comptes ne risquent rien :** une mise à jour ne remplace que les deux programmes, `riotdroid.exe` et `riotdroidw.exe`, jamais Android ni les données des comptes. `comptes.toml` et `config.toml` sont d'abord copiés dans `%APPDATA%\RiotDroid\sauvegardes\<ancienne version>`. La nouvelle version doit démarrer et lire la même liste de comptes, sinon elle est jetée et l'ancienne continue.

**Coupure de courant pendant une mise à jour :** si RiotDroid ne s'ouvre plus, relance `RiotDroid-Installateur.exe` (la dernière version). Tes comptes sont gardés.

## Utilisation

Ouvre « RiotDroid », sur le bureau ou dans le menu Démarrer : la fenêtre des comptes, « RiotDroid — Comptes », s'affiche sans terminal. Elle liste tes comptes sous « Comptes » et reste ouverte à côté de Riot Mobile.

Seule la préparation d'Android ouvre une fenêtre noire où tu as quelque chose à faire. L'installation de la caméra peut aussi en montrer une, le temps de la copie, après la demande de droits de Windows ; en cas d'échec, elle reste ouverte pour que tu lises l'erreur.

### Premier lancement

1. Si la fenêtre propose « Préparer Android », clique dessus et suis la fenêtre noire. À la fin, choisis le fichier Riot Mobile (ou plus tard : voir [Installer Riot Mobile](#installer-riot-mobile-depuis-la-fenêtre)).
2. S'il manque Riot Mobile, un encadré « Il manque Riot Mobile » le propose au-dessus de « Comptes ».
3. Sans compte, la fenêtre affiche « Aucun compte pour l'instant. » et le champ « Nom du compte » est déjà ouvert : tape un nom, puis « Créer et ouvrir ».
4. Connecte-toi à ton compte Riot dans la fenêtre de Riot Mobile.

### Ouvrir et changer de compte

Clique sur « Ouvrir » (ou double-clique sur la ligne du compte). La fenêtre de Riot Mobile s'ouvre avec un [écran de chargement](#écran-de-chargement), et la ligne devient une grande carte, « Ouvert » quand le compte est prêt. Si Android est déjà prêt (« Android est prêt », voir [Android à l'avance](#android-à-lavance)), il n'y a pas à attendre son démarrage. Si tu cliques pendant « Android se prépare… », la fenêtre de Riot Mobile s'ouvre tout de suite aussi, avec le nom du compte et « Démarrage d'Android », et la ligne affiche « Démarrage… » ; le compte s'ouvre dès qu'Android est prêt, sans second clic. RiotDroid attend le démarrage d'Android 180 s au plus, puis abandonne.

Pour changer de compte, clique sur « Ouvrir » à côté d'un autre : la fenêtre de Riot Mobile bascule dessus, et sa ligne passe par « Ouverture… » avant « Ouvert ». Sur le compte ouvert, le bouton devient « Afficher » et ramène Riot Mobile au premier plan.

### Ajouter un compte

« Ajouter un compte », tape son nom, puis « Créer et ouvrir » (ou Entrée). « Annuler » (ou Échap) referme le champ.

### Renommer un compte

Clique sur « … » à droite du compte, puis « Renommer ». Le nouveau nom suit les mêmes règles qu'un nouveau compte ; changer seulement les majuscules est permis. Les données et la connexion à Riot sont gardées, et Android n'a pas besoin de démarrer. Le raccourci du bureau est renommé s'il existait. Ferme d'abord Riot Mobile.

### Supprimer un compte

Ferme d'abord Riot Mobile. Clique sur « … » à droite du compte, puis « Supprimer », retape son nom exact (majuscules comprises) et confirme avec « Supprimer ». **Irréversible** : toutes les données de ce compte dans l'émulateur sont effacées. La suppression prend une à deux minutes.

### Installer Riot Mobile depuis la fenêtre

Riot Mobile fermé, clique sur « Installer Riot Mobile… » et choisis le fichier que tu as téléchargé. Le bouton est :

- dans l'encadré à bord vert « Il manque Riot Mobile » (« Télécharge son fichier (.apk, .xapk ou .apkm), puis installe-le ici. »), quand RiotDroid sait qu'il manque, ou quand il ne sait pas encore et qu'aucun compte n'existe ;
- sinon, en bas de la fenêtre.

Si l'ouverture d'un compte échoue parce que Riot Mobile manque, la fenêtre affiche « Riot Mobile n'est pas encore installé. ».

**Où trouver le fichier :** « Où le trouver ? », à côté du bouton, affiche l'aide à la place de la liste :

> Riot Mobile n'est pas fourni avec RiotDroid. On le trouve par exemple sur APKMirror.
>
> 1. Ouvre la page et choisis la version la plus récente.
> 2. Télécharge le fichier « APK » ou « BUNDLE ».
> 3. Reviens ici et clique sur « Installer Riot Mobile… ».

« Ouvrir APKMirror » ouvre la [page de Riot Mobile](https://www.apkmirror.com/apk/riot-games-inc/league-friends/) dans ton navigateur ; « Retour » (ou Échap) revient à la liste. L'aide se termine par cet avertissement :

> Riot Mobile appartient à Riot Games et APKMirror est un site indépendant. RiotDroid n'est lié ni à l'un ni à l'autre, ne vérifie pas ce fichier et n'est pas responsable de ce qu'il contient ni de ses conséquences.

### Réglages

Le bouton « Réglages », en bas de la fenêtre des comptes, ouvre un écran pour tout régler sans terminal ni fichier : affichage, caméra, Android, RiotDroid et une partie « Avancé », repliée. Un réglage simple s'enregistre tout de suite. Quand il s'applique :

| Réglage | Quand |
| --- | --- |
| Animations, zone filmée, image à l'endroit, recherche des mises à jour | Aussitôt, même avec un compte ouvert |
| Caméra, rendu, cœurs, mémoire, mise en veille, dossier, ports, nom de l'appareil | Au prochain démarrage d'Android |
| Attente maximale, nom de l'application | À la prochaine ouverture d'un compte |

En quittant l'écran, un Android préparé à l'avance redémarre une seule fois, s'il le faut. Si un compte est ouvert, « Redémarrer Android maintenant » ferme Riot Mobile et rouvre le même compte ; sans clic, le changement attend sa fermeture. La zone filmée en direct demande d'accepter une fois « Mettre à jour la caméra » (droits administrateur).

- **Affichage** : « Animations » (l'écran de chargement est immobile et ne change qu'à chaque étape, sans fondu à la fin) et « Préparer Android à l'avance » (décochée, Android ne démarre que quand tu ouvres un compte ; s'il attendait sans compte, il s'éteint).
- **Caméra** : « Utiliser la caméra », « Zone filmée » (de 200 à 1000 pixels), et l'installation ou le retrait de la webcam.
- **Android** : le rendu (carte graphique ou rendu logiciel, plus lent mais plus sûr), « Cœurs » et « Mémoire » (voir [Cœurs et mémoire](#cœurs-et-mémoire-dandroid)), « Remettre l'image à l'endroit », « Mise en veille d'Android (expérimental) » (voir [Mise en veille](#mise-en-veille-dandroid)), « Éteindre Android » et « Réparer Android », qui ouvre la fenêtre noire de l'installation pour relire les licences de Google.
- **RiotDroid** : « Chercher les mises à jour au démarrage », « Chercher une mise à jour », « Vérifier l'ordinateur », « Recréer le raccourci du bureau » et « Désinstaller RiotDroid… » (pour une copie posée par l'installateur, voir [Désinstallation](#désinstallation)).
- **Avancé** : le dossier d'Android (« Choisir… » ouvre une fenêtre), l'attente maximale du démarrage, les deux ports, le nom de l'appareil et le nom de l'application. Rien n'est écrit avant « Enregistrer ». Changer le dossier ou l'appareil fait chercher Android de nouveau, donc les comptes, ailleurs. « Remettre les réglages d'origine » demande une confirmation. Ces réglages ne se changent pas tant qu'un compte est ouvert.

Les réglages de la fenêtre sont dans `%APPDATA%\RiotDroid\reglages.toml` (animations et préchargement) ; les autres sont dans `config.toml` (voir [Configuration](#configuration)). Si `reglages.toml` est absent ou illisible, tout est coché.

### Android à l'avance

Pour qu'un compte s'ouvre plus vite, la fenêtre des comptes démarre Android en arrière-plan, sans rien afficher d'autre que « Android se prépare… », puis « Android est prêt » en bas.

**Coût : Android garde sa mémoire (4 Go, sauf si tu as choisi autre chose) tant que la fenêtre des comptes est ouverte.** Pour le couper : « Réglages », puis décoche « Préparer Android à l'avance ».

- **Quand il démarre :** à l'ouverture de la fenêtre (sauf si un raccourci de compte ouvre déjà un compte), quand tu recoches la case, et après une suppression, une installation, l'installation de la caméra ou la préparation d'Android. **Pas** après la fermeture de Riot Mobile, pour ne pas ralentir une partie qui commence.
- **Quand il s'éteint :** quand tu fermes la fenêtre des comptes sans compte ouvert. S'il est en plein démarrage, RiotDroid attend la fin avant de l'éteindre, et pendant un travail (suppression, installation…), la fin du travail. Un compte ouvert n'est jamais fermé.
- **Pendant ce temps :** installer Riot Mobile et supprimer un compte attendent qu'Android soit prêt et s'en servent ; la mise à jour et la caméra l'éteignent d'abord. Si tu fermes la fenêtre avant que le travail ait commencé, il est abandonné.
- **S'il ne démarre pas :** rien n'est affiché. « Ouvrir » réessaie et montre l'erreur.

### Cœurs et mémoire d'Android

« Réglages », « Android » : deux listes, sur « Automatique » au départ.

- **Cœurs :** l'automatique donne la moitié des processeurs du PC, entre 2 et 6. Sur le PC des essais, passer de 4 à 6 cœurs a ouvert un compte en 44 s au lieu de 47.
- **Mémoire :** l'automatique donne 4 Go. Le choix va de 2 à 8 Go, sans dépasser la moitié de la mémoire du PC. L'effet sur la vitesse n'a pas été mesuré.
- Ce qu'Android prend, tes jeux ne l'ont plus. Si Android ne démarre plus après un changement, remets « Automatique ».

Dans `config.toml`, pour la même chose à la main (0 : automatique ; une valeur impossible est ramenée à la plus proche) :

```toml
coeurs = 6
memoire = 4
```

### Mise en veille d'Android

**Expérimental, décoché par défaut : après une reprise, Android peut se figer.** Si l'image ne bouge plus, ferme la fenêtre, décoche la case et rouvre ton compte.

Une fois la case cochée, quand tu fermes Riot Mobile, RiotDroid enregistre l'état d'Android. À l'ouverture suivante, il le reprend au lieu de tout redémarrer. L'enregistrement se fait fenêtre fermée ; un compte rouvert pendant ce temps attend sa fin.

- **Elle ne sert qu'une fois**, et seulement après une fermeture normale. Après un plantage, une coupure ou Ctrl+C, Android redémarre à froid.
- **Elle est abandonnée** si l'émulateur, la caméra ou un réglage d'Android a changé, et effacée avec un compte supprimé.
- **Place sur le disque :** jusqu'à la taille de la mémoire donnée à Android (4 Go en automatique).
- **Conditions :** rendu par la carte graphique et émulateur 37.3.10 au moins (« Réparer Android » le met à jour).
- **L'activer :** « Réglages », « Android », coche « Mise en veille d'Android (expérimental) » (`veille = true` dans `config.toml`). Décochée de nouveau, la place est rendue à l'ouverture suivante.

### Applis Android désactivées

RiotDroid désactive dans Android des applis de Google inutiles à Riot Mobile (YouTube, Maps, Gmail, Photos, Messages, Agenda, Horloge…), pour qu'il s'ouvre plus vite. La liste exacte est `UNNEEDED_APPS`, dans `src/users.rs`. Le navigateur et les services Google sont gardés.

### Écran de chargement

La fenêtre de Riot Mobile affiche, pendant qu'un compte s'ouvre, un téléphone dans un cadre de scan, le nom du compte, l'étape en cours (« Démarrage d'Android », « Ouverture du compte », « Lancement de Riot Mobile ») et un trait de progression. Le cadre se resserre à mesure que l'ouverture avance, puis fond vers l'écran d'Android. Le même écran couvre un changement de compte. La case « Animations » (voir [Réglages](#réglages)) le rend immobile.

Fermer la fenêtre pendant le premier chargement annule l'ouverture : Riot Mobile n'est pas lancé et Android s'éteint (à la fin de son démarrage, s'il n'est pas terminé). La fermer pendant un changement de compte ne lance pas non plus Riot Mobile sur le nouveau compte.

### Mettre à jour

Voir [Mises à jour](#mises-à-jour) : « Mettre à jour » dans le bandeau, ou la ligne « 1.0.0 → 1.1.0 » en bas.

### Fermer la fenêtre des comptes

Fermer la fenêtre des comptes **ne ferme pas Riot Mobile**. Une suppression, une installation ou une mise à jour en cours se termine aussi. Sans compte ouvert, [Android préparé à l'avance](#android-à-lavance) s'éteint, ce qui peut prendre un moment.

### Contrôles dans la fenêtre de Riot Mobile

- Clic gauche : toucher.
- Clic maintenu et déplacement : glisser.
- Molette : défilement.
- Clavier : saisie de texte.
- Ctrl+V (ou Maj+Inser) : coller du texte copié dans Windows, par exemple un mot de passe. Le texte est tapé dans le champ sélectionné, sans passer par le presse-papiers d'Android. Seuls les lettres sans accent, chiffres et symboles courants sont acceptés (2000 caractères au plus) : sinon rien n'est collé et le titre de la fenêtre dit pourquoi.
- Échap : retour Android.

### Fermer Riot Mobile

Fermer la fenêtre de Riot Mobile éteint l'émulateur si RiotDroid l'a démarré lui-même, à l'avance ou non, même si la fenêtre des comptes reste ouverte. Un émulateur `riotdroid` que tu as lancé par `riotdroid start` est réutilisé et laissé en marche.

## Dans un terminal

La commande `riotdroid` (équivalente à `riotdroid run`) fait la même chose sans la fenêtre des comptes. RiotDroid te demande d'abord quel compte ouvrir, puis ouvre la fenêtre de Riot Mobile sur l'[écran de chargement](#écran-de-chargement), démarre l'émulateur sans fenêtre, attend la fin du démarrage d'Android (180 s au plus), ouvre Riot Mobile et affiche l'écran. L'émulateur démarre à froid, sauf si la [mise en veille](#mise-en-veille-dandroid) est activée.

Au double-clic sur `riotdroid.exe`, la console reste ouverte en cas d'erreur (« Appuie sur Entrée pour fermer. ») pour que tu puisses lire le message.

Sans compte, `riotdroid` demande le nom du premier, le crée, puis ouvre Riot Mobile. Si Riot Mobile n'est pas installé, RiotDroid s'arrête avec : « Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`. »

### Commandes

| Commande | Effet |
| --- | --- |
| `riotdroid` ou `riotdroid run` | Menu des comptes, puis démarre tout et affiche Riot Mobile |
| `riotdroid --compte <nom>` | Ouvre directement ce compte, sans menu |
| `riotdroid comptes` | Liste les comptes |
| `riotdroid compte ajouter <nom>` | Ajoute un compte (et son raccourci) |
| `riotdroid compte renommer <ancien> <nouveau>` | Renomme un compte (ses données sont gardées) |
| `riotdroid compte supprimer <nom>` | Supprime un compte et toutes ses données |
| `riotdroid install <fichier>` | Installe Riot Mobile depuis un .apk, .xapk ou .apkm |
| `riotdroid doctor` | Diagnostic de la machine |
| `riotdroid maj` | Cherche et installe une mise à jour |
| `riotdroid --version` | Affiche la version |
| `riotdroid setup` | Prépare Java, l'hyperviseur, Android et l'appareil virtuel |
| `riotdroid camera installer` | Installe ou met à jour la webcam « RiotDroid Camera » (droits administrateur) |
| `riotdroid camera desinstaller` | Retire la webcam (droits administrateur) |
| `riotdroid shortcut` | Crée le raccourci RiotDroid (fenêtre des comptes) sur le bureau |
| `riotdroid shortcut --compte <nom>` | Crée le raccourci d'un compte sur le bureau |
| `riotdroid start` | Démarre seulement l'émulateur |
| `riotdroid stop` | Arrête l'émulateur |

### Les comptes

- **Menu** : `riotdroid` affiche les comptes numérotés ; tape un numéro pour l'ouvrir, ou `a` pour en ajouter un.
- **Directement** : `riotdroid --compte "Mon Smurf"` ouvre ce compte sans menu (majuscules et minuscules indifférentes). Un nom inconnu donne la liste des comptes.
- **Liste** : `riotdroid comptes`.
- **Ajout** : `riotdroid compte ajouter "Mon Smurf"`, ou `a` dans le menu.
- **Suppression** : `riotdroid compte supprimer "Mon Smurf"`. Pour confirmer, tape le nom exact du compte. **Irréversible**.

### Installer Riot Mobile en ligne de commande

```
riotdroid install "C:\Users\moi\Downloads\Riot Mobile.xapk"
```

### Arrêter l'émulateur

Ctrl+C dans la console arrête aussi l'appareil virtuel `riotdroid` (et lui seul, jamais l'émulateur d'un autre programme), même s'il avait été démarré avant RiotDroid.

Si tu fermes la console avec la croix, Windows peut couper RiotDroid avant la fin de l'arrêt et l'émulateur peut rester en marche : `riotdroid stop` l'arrête.

## Installer Riot Mobile (sans Google)

RiotDroid ne télécharge jamais Riot Mobile lui-même. Télécharge son fichier où tu veux (.apk, .xapk ou .apkm), puis clique sur « Installer Riot Mobile… » dans la fenêtre des comptes, ou utilise [la commande](#installer-riot-mobile-en-ligne-de-commande).

- Un .apk simple est installé tel quel ; d'un .xapk ou d'un .apkm, RiotDroid installe tous les .apk qu'il contient (les autres fichiers, comme les .obb, sont ignorés avec un avertissement).
- Riot Mobile est installé une seule fois, pour **tous les comptes**. Pour une nouvelle version, refais la même opération avec le nouveau fichier : elle remplace l'ancienne pour tous les comptes, sans toucher à leurs données.
- Les .apkm chiffrés ne sont pas lisibles : prends alors un .apk ou un .xapk.
- Si le fichier installé n'est pas Riot Mobile, RiotDroid le dit.
- L'émulateur est démarré sans fenêtre si besoin, puis arrêté s'il ne tournait pas avant.

## Comptes Riot

Chaque compte Riot a ses propres données (données de l'appli, connexion, clés) : RiotDroid le range dans son propre utilisateur Android. Android et Riot Mobile sont communs à tous les comptes.

Les comptes se gèrent dans la [fenêtre des comptes](#utilisation) ou [dans un terminal](#les-comptes).

Nom d'un compte : 1 à 32 caractères, lettres (accents compris), chiffres, espace, `-` et `_`, sans espace au début ni à la fin. Deux comptes ne peuvent pas avoir le même nom, même avec des majuscules différentes.

La liste des comptes est dans `%APPDATA%\RiotDroid\comptes.toml`. Si ce fichier est abîmé, RiotDroid le nomme et s'arrête sans jamais l'écraser : corrige-le ou supprime-le.

Le titre de la fenêtre de Riot Mobile donne le compte ouvert : « RiotDroid — Mon Smurf ».

## Raccourcis du bureau

Le raccourci « RiotDroid » (avec son icône) ouvre la fenêtre des comptes. L'installateur le propose (case cochée par défaut) ; installer de nouveau avec la case décochée le retire. Avec une copie compilée toi-même, c'est la préparation d'Android qui le crée. Pour le recréer :

```
riotdroid shortcut
```

Chaque compte a aussi son raccourci, « RiotDroid - <nom> », qui ouvre la fenêtre des comptes et ce compte, sans terminal (`riotdroidw --compte "<nom>"`). Il est créé à l'ajout du compte et supprimé à sa suppression. Pour le recréer :

```
riotdroid shortcut --compte "Mon Smurf"
```

Avec une copie compilée toi-même, si tu déplaces `riotdroid.exe` et `riotdroidw.exe` (garde-les côte à côte), relance `riotdroid shortcut` (et `riotdroid shortcut --compte <nom>` pour chaque compte).

## Depuis une ancienne version (image avec Play Store)

Les premières versions de RiotDroid utilisaient l'image Android avec Play Store, qui demande un compte Google. La fenêtre des comptes propose alors « Préparer Android » ; dans la fenêtre noire (comme avec `riotdroid` ou `riotdroid setup` dans un terminal), RiotDroid demande :

> L'appareil virtuel utilise l'image avec Play Store, qui demande un compte Google. Il va être recréé sans Play Store : les données de l'émulateur seront effacées et l'ancienne image (~1,5 Go) supprimée. Continuer ? (o/N)

- `o` : l'émulateur est arrêté, l'image sans Play Store installée, l'appareil virtuel recréé et l'ancienne image supprimée. Installe ensuite Riot Mobile (« Installer Riot Mobile… » ou `riotdroid install <fichier>`), puis ajoute tes comptes.
- Toute autre réponse : rien n'est touché, et la préparation s'arrête. Recommence quand tu veux faire le remplacement.

## Limites des comptes

- **Un seul compte affiché à la fois** : il n'y a qu'un Android, et ouvrir un compte arrête les autres. Si RiotDroid est déjà ouvert, lancer un compte (« Ouvrir », son raccourci, ou `riotdroid` puis ton choix au menu) fait passer la fenêtre de Riot Mobile sur ce compte, sans redémarrer l'émulateur ni la caméra. Avec `riotdroid`, le nouveau terminal affiche « RiotDroid est déjà ouvert » ; il ne se ferme tout seul que s'il a été ouvert par un raccourci ou un double-clic. Pendant le changement, clics, clavier et collage sont ignorés ; s'il échoue, le titre dit pourquoi et relancer le compte réessaie.
- **63 comptes** au plus.
- Les données d'un compte supprimé sont **perdues** : il faudra se reconnecter à Riot Mobile si tu recrées le compte.
- Un compte supprimé dans l'émulateur par un autre moyen que RiotDroid ne s'ouvre plus : RiotDroid explique comment le retirer (`riotdroid compte supprimer`) puis le recréer.

## Caméra = écran du PC

Pour scanner un QR code (connexion au client Riot sur PC, par exemple), Riot Mobile utilise comme caméra la zone de ton écran **autour de la souris**, délimitée par un cadre vert. RiotDroid a sa propre webcam, « RiotDroid Camera », qui marche pour tous les comptes. Elle demande **Windows 11**.

### Installation

Une seule fois, Riot Mobile fermé. La fenêtre des comptes affiche « La caméra (scan du QR code) n'est pas installée » : clique sur « Installer ». Ou, dans un terminal :

```
riotdroid camera installer
```

Windows demande les droits administrateur : la webcam est copiée dans `%ProgramFiles%\RiotDroid`. Quand `riotdroid setup` s'exécute, il la propose aussi à la fin (`o/N`). Tant que la caméra est activée (`camera`, voir [Réglages de la caméra](#réglages-de-la-caméra)), `riotdroid doctor` dit si elle est installée et à jour. Si la webcam a changé avec une mise à jour, la fenêtre des comptes affiche « La caméra a changé » avec « Mettre à jour », et la commande `riotdroid` le propose au lancement (droits administrateur).

### Utilisation

1. Lance RiotDroid comme d'habitude. Aucun cadre à l'écran pour l'instant.
2. Dans Riot Mobile, ouvre le scan : un cadre vert carré apparaît autour de la souris et la suit.
3. Pose la souris sur le QR code : ce qui est dans le cadre est ce que voit Riot Mobile. Quand il ferme la caméra, le cadre disparaît.

La zone fait 400 × 400 pixels réels. Près d'un bord, elle est décalée pour rester entière sur l'écran où se trouve la souris. Le cadre n'est pas dans l'image, laisse passer les clics, et le pointeur de la souris n'est pas filmé.

### Réglages de la caméra

Dans [Réglages](#réglages), « Zone filmée » (de 200 à 1000 pixels). Dans `config.toml` (voir [Configuration](#configuration)), pour la même chose à la main (une valeur hors limites est ramenée à la plus proche) :

```toml
camera_zone = 600
```

Pour ne pas utiliser la caméra :

```toml
camera = false
```

### Vie privée

- **Pas de cadre, pas de capture** : l'écran n'est filmé que pendant qu'une application utilise la webcam, et le cadre est alors affiché.
- La webcam n'existe que pendant que RiotDroid tourne avec la caméra, **y compris pendant qu'Android se prépare ou est prêt** ([Android à l'avance](#android-à-lavance)), fenêtre de Riot Mobile pas encore ouverte : elle existe alors sans filmer. Pendant ce temps, **toute application de ta session** peut l'ouvrir, comme n'importe quelle webcam : le cadre apparaît alors aussi.
- L'image passe par le fichier `%ProgramData%\RiotDroid\camera\image.bin`, réservé à toi, aux administrateurs et à Windows (dont son service caméra). Il est effacé et supprimé à la fermeture.

### À savoir

- Si un émulateur `riotdroid` tournait déjà (lancé par `riotdroid start`, par exemple), il est réutilisé **sans la caméra** : elle sera active au prochain démarrage (`riotdroid stop` puis relance).
- Si Riot Mobile ne détecte pas un QR code affiché dans le navigateur (activation de la double authentification, par exemple), mets le navigateur en plein écran (F11), puis repose la souris sur le QR code.
- Si Riot Mobile annonce une position inconnue et refuse la connexion, ferme complètement le client Riot et RiotDroid, rouvre-les et scanne un nouveau QR code. Cette position vient des serveurs de Riot, pas du GPS de l'émulateur.
- Si la webcam n'est pas installée ou ne démarre pas, RiotDroid s'ouvre quand même, sans caméra, avec un message `⚠` qui dit ce qui ne va pas.

### Pas encore essayé

L'installation, le cadre et la connexion au client Riot par QR code fonctionnent sur un vrai Windows 11. Reste à essayer :

- la position du cadre avec plusieurs écrans ou une mise à l'échelle (125 %, 150 %) ;
- la disparition du cadre et de la webcam à la fermeture (fenêtre de Riot Mobile, Ctrl+C, console) ;
- une autre webcam virtuelle active ;
- le refus de la demande de droits et le retrait de la webcam ;
- le changement de compte dans la fenêtre déjà ouverte.

### Tu avais utilisé la caméra avec OBS ?

RiotDroid ne se sert plus d'OBS. Si une ancienne version l'a utilisé, il reste dans OBS une collection de scènes et un profil nommés « RiotDroid » : supprime-les (menus **Collection de scènes** et **Profil** : sélectionne « RiotDroid », puis **Supprimer**). La ligne `obs_path` de `config.toml`, si tu l'avais ajoutée, est ignorée : tu peux l'effacer.

## Configuration

La plupart de ces réglages se font dans [Réglages](#réglages). Le fichier reste disponible pour qui le préfère : `%APPDATA%\RiotDroid\config.toml`, facultatif. Toutes les valeurs ont une valeur par défaut. RiotDroid le réécrit quand tu changes un réglage dans la fenêtre : seules les clés changées sont touchées, et les commentaires sont gardés. Un nom de réglage mal écrit est ignoré : « Réglages », « Vérifier l'ordinateur » et le terminal le signalent, avec le nom le plus proche. Si le fichier devient illisible, la fenêtre le signale et propose de remettre les réglages d'origine (il est gardé à côté, sous un autre nom). Si l'image de l'écran apparaît à l'envers, ajoute :

```toml
flip_frames = true
```

L'émulateur utilise la carte graphique (`gpu = "host"` par défaut). Si l'écran reste noir, clignote ou si l'émulateur plante au démarrage (pilote graphique incompatible), passe au rendu logiciel, plus lent mais plus sûr :

```toml
gpu = "swiftshader_indirect"
```

## Désinstallation

Au choix :

- dans la fenêtre des comptes : **Réglages**, **Désinstaller RiotDroid…** (Riot Mobile fermé) ;
- dans le menu Démarrer : **Désinstaller RiotDroid** ;
- dans Windows : **Paramètres**, **Applications**, **Applications installées**, **RiotDroid**, **Désinstaller**.

Par la fenêtre des comptes, RiotDroid éteint Android et se ferme tout seul. Sinon, ferme RiotDroid avant, fenêtre des comptes comprise.

Rien n'est retiré avant ta confirmation. Le programme, les raccourcis, la commande `riotdroid` et la webcam sont retirés (Windows demande les droits administrateur pour la webcam). Une question séparée propose d'effacer aussi Android et **tous les comptes** ; la réponse par défaut est **Non**, et dans ce cas une réinstallation retrouve tout.

Si tu avais choisi un autre dossier Android (`sdk_dir` dans `config.toml`), il n'est jamais effacé : supprime-le toi-même.

Avec une copie compilée toi-même : `riotdroid stop`, puis `riotdroid camera desinstaller` **avant** de supprimer `riotdroid.exe` et `riotdroidw.exe`, puis supprime les raccourcis et, si tu veux tout effacer, `%LOCALAPPDATA%\RiotDroid` et `%APPDATA%\RiotDroid`.

## Licence

RiotDroid est sous licence MIT : voir [LICENSE](LICENSE). Les programmes contiennent aussi des composants d'autres auteurs, dont les licences sont réunies dans [LICENCES-TIERCES.txt](LICENCES-TIERCES.txt) (écrit par `python3 tools/licences.py`, à relancer après tout changement de dépendance).

Riot Mobile, Android et Java gardent leurs propres licences et ne sont pas fournis avec RiotDroid.

## Compiler soi-même

Avec Rust 1.95 ou plus récent :

```
cargo build --release
```

Les exécutables sont `target\release\riotdroid.exe` et `target\release\riotdroidw.exe` (la fenêtre des comptes) : garde-les dans le même dossier. Ils ne se mettent pas à jour tout seuls.

## Publier une version

1. Change `version` dans `Cargo.toml`, lance `cargo build` (qui met `Cargo.lock` à jour), écris les nouveautés de cette version en haut de `NOUVEAUTES.md` (partie `## X.Y.Z`) et committe les trois fichiers. Cette partie est affichée sur la page de la version : sans elle, la vérification échoue et rien n'est publié.
2. Pousse et attends que la vérification (`.github/workflows/verifier.yml`) passe : n'étiquette jamais avant, la publication ne refait pas l'essai sous Wine.
3. Étiquette ce commit avec la même version, puis pousse l'étiquette :

```
git tag v1.1.0
git push origin v1.1.0
```

4. Une fois la version publiée, crée sa branche d'archive, qui porte son numéro sans `v` et ne change plus jamais :

```
git push origin "v1.1.0^{commit}:refs/heads/1.1.0"
```

`.github/workflows/publier.yml` compile, construit l'installateur, l'essaie sur un vrai Windows, puis publie la version avec `RiotDroid-Installateur.exe`, `riotdroid.exe`, `riotdroidw.exe`, `version.toml` et `LICENCES-TIERCES.txt`. La version n'est visible qu'une fois complète, et les copies installées la proposent aussitôt. Le dépôt doit être public. Une version déjà publiée n'est jamais remplacée : pour corriger, publie un numéro plus haut.

Facultatif, mais conseillé : protège les étiquettes `v*` par une règle GitHub (**Settings**, **Rules**, **Rulesets**, **New tag ruleset**, motif `v*`, restreindre la création, la modification et la suppression), pour que toi seul puisses déclencher une publication. Dans la règle, ajoute **Repository admin** à la **Bypass list** (sinon tu ne peux plus pousser tes étiquettes) et mets **Enforcement status** sur **Active** (sinon la règle ne s'applique pas).

Le fichier `tests/fixtures/comptes-1.0.0.toml` ne change jamais : il vérifie que les comptes écrits par la 1.0.0 restent lisibles.
