# Tout régler depuis la fenêtre, et renommer un compte — conception

## But

Tout ce qui se règle par une commande `riotdroid` ou dans `config.toml` se règle aussi dans la fenêtre des comptes, sans terminal ni fichier à modifier. Un compte peut aussi être renommé.

## Ce qui manque aujourd'hui

| Terminal ou fichier | Dans la fenêtre |
| --- | --- |
| `doctor` | « Vérifier l'ordinateur » |
| `shortcut` | « Recréer le raccourci du bureau » |
| `shortcut --compte NOM` | « Créer un raccourci » dans le menu « … » du compte |
| `camera installer` à la demande, `camera desinstaller` | « Installer la caméra », « Retirer la caméra » |
| `maj` à la demande | « Chercher une mise à jour » |
| `setup` quand Android est déjà installé | « Réparer Android » |
| `stop` | « Éteindre Android » |
| `camera`, `camera_zone`, `gpu`, `flip_frames`, `maj` | réglages simples |
| `sdk_dir`, `boot_timeout_secs`, `console_port`, `grpc_port`, `avd_name`, `package` | partie « Avancé » |
| *(nouveau)* `compte renommer ANCIEN NOUVEAU` | « Renommer » dans le menu « … » du compte |

Déjà couverts : ouvrir, ajouter, supprimer et lister les comptes, `install`, premier `setup`, désinstallation. `start` est couvert par « Préparer Android à l'avance ». Les commandes cachées ne servent qu'à l'installateur et à la fenêtre.

## Écran « Réglages »

Le bouton « Réglages » ouvre un écran à la place de la liste, comme « Où le trouver ? ». Il défile, tient dans la fenêtre à sa taille minimale (360 × 420) et se quitte par « Retour » ou Échap.

1. **Affichage** : « Animations », « Préparer Android à l'avance ».
2. **Caméra** : « Utiliser la caméra » ; « Zone filmée » (curseur de 200 à 1000 pixels, par pas de 50) ; l'état de la caméra avec « Installer la caméra », « Mettre à jour la caméra » ou « Retirer la caméra ».
3. **Android** : « Affichage » (« Carte graphique (rapide) » = `host`, « Sans carte graphique (secours, lent) » = `swiftshader_indirect`, et la valeur du fichier si c'en est une autre) ; « Remettre l'image à l'endroit » ; « Éteindre Android » ; « Réparer Android ».
4. **RiotDroid** : « Chercher les mises à jour au démarrage » ; « Chercher une mise à jour » avec sa réponse ; « Vérifier l'ordinateur » ; « Recréer le raccourci du bureau » ; « Désinstaller RiotDroid… ».
5. **Avancé**, replié : dossier d'Android (avec « Choisir… »), attente maximale du démarrage, deux ports, nom de l'appareil Android, nom de l'application. Un avertissement dit que changer le dossier ou l'appareil fait chercher Android, donc les comptes, ailleurs. Rien n'est écrit avant « Enregistrer ». « Remettre les réglages d'origine » demande une confirmation.

Les mises à jour et la désinstallation n'apparaissent que pour une copie posée par l'installateur.

## Règles

- **`config.toml` devient modifiable par RiotDroid.** Seules les clés changées sont écrites ; les commentaires, l'ordre et les clés inconnues sont gardés. L'écriture est atomique, et le résultat est relu avant de remplacer le fichier.
- **Fichier illisible** : jamais modifié clé par clé. La fenêtre montre l'erreur et propose « Remettre les réglages d'origine », qui le renomme `config.toml.ancien` (en remplaçant un ancien `.ancien`).
- **Effet** : les réglages simples s'enregistrent tout de suite et valent au prochain démarrage d'Android. Un Android préparé à l'avance redémarre une seule fois, en quittant l'écran. Si un compte est ouvert, l'écran dit : « Ces changements s'appliqueront au prochain démarrage de Riot Mobile. »
- **« Avancé » et sa remise à zéro** sont bloqués tant qu'un compte est ouvert (« Ferme d'abord Riot Mobile. »).
- **Bornes** : attente de 30 à 1800 secondes ; port de l'émulateur pair, de 5554 à 5682 ; port de l'image de 1024 à 65535, différent du premier et du suivant ; nom de l'appareil en lettres sans accent, chiffres, `.`, `_`, `-` ; nom de l'application en lettres sans accent, chiffres, `.`, `_` ; dossier en chemin complet. L'erreur est écrite sous le champ.
- **« Vérifier l'ordinateur » et les raccourcis** marchent même pendant qu'un compte est ouvert, et la vérification même sans Android.
- **« Éteindre Android »** ne le laisse pas redémarrer de lui-même ; ouvrir un compte le redémarre.
- **« Réparer Android »** ouvre la même fenêtre noire qu'à l'installation : les licences de Google s'y lisent et s'y acceptent à la main. Elle garde l'appareil existant, donc les comptes, sauf réponse contraire de l'utilisateur.
- **Messages** : aucun message montré dans la fenêtre ne demande de taper une commande ni de modifier `config.toml` ; il nomme le bouton correspondant. Dans le terminal, rien ne change.

## Renommer un compte

- « Renommer » ouvre un champ rempli avec le nom actuel. Mêmes règles que pour un nouveau compte ; changer seulement les majuscules est permis.
- Les données et la connexion à Riot sont gardées, et Android n'a pas besoin de démarrer : l'utilisateur Android garde son nom d'origine, noté dans `comptes.toml` (`nom_android`, écrit seulement s'il diffère du nom du compte). Un fichier d'avant se lit sans changement.
- Le raccourci du bureau est renommé s'il existait. Un échec du raccourci est un avertissement : le compte est quand même renommé. Un raccourci épinglé ailleurs doit être refait.
- Bloqué tant que Riot Mobile est ouvert.
- Une version plus ancienne de RiotDroid ne sait pas ouvrir un compte renommé ; elle ne l'efface pas.

## Contrôle

Un test échoue si une commande visible ou une clé de `config.toml` n'a pas d'équivalent déclaré dans la fenêtre. Un autre échoue si un message du programme cite une commande que la fenêtre ne sait pas traduire. Essai sur un vrai PC Windows avant toute publication.
