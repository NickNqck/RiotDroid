# Installer Riot Mobile, Android à l'avance, écran de chargement

## But (demande de NickNqck, 22/12/2026)

1. « Installer Riot Mobile… » se remarque, et la fenêtre aide à trouver le fichier, en disant qu'il n'est pas de nous.
2. Android démarre en arrière-plan dès que RiotDroid est ouvert : un compte s'ouvre plus vite.
3. Une vraie animation pendant le chargement de la fenêtre de Riot Mobile, sans saccade, qu'on peut couper et remettre à tout moment.

## 1. Installer Riot Mobile

RiotDroid retient si Riot Mobile est installé dans `<avd>.avd/riot-mobile.txt` (`oui` ou `non`), à côté du disque d'Android : recréer l'appareil l'efface avec lui. Fichier absent ou autre contenu : inconnu.

- **Absent, ou inconnu sans aucun compte :** un encadré à bord vert, au-dessus de « Tes comptes » : « Il manque Riot Mobile », « Télécharge son fichier (.apk, .xapk ou .apkm), puis installe-le ici. », le bouton vert « Installer Riot Mobile… » et « Où le trouver ? ».
- **Dans tous les autres cas :** en bas, un vrai bouton avec un fond, à la place du texte gris, et « Où le trouver ? » à côté.
- **« Où le trouver ? »** ouvre un écran d'aide à la place de la liste :
  - « Riot Mobile n'est pas fourni avec RiotDroid. On le trouve par exemple sur APKMirror. »
  - « 1. Ouvre la page et choisis la version la plus récente. » « 2. Télécharge le fichier « APK » ou « BUNDLE ». » « 3. Reviens ici et clique sur « Installer Riot Mobile… ». »
  - Boutons « Ouvrir APKMirror » (`https://www.apkmirror.com/apk/riot-games-inc/league-friends/`, dans le navigateur), « Installer Riot Mobile… » et « Retour ». Échap revient aussi.
  - « Riot Mobile appartient à Riot Games et APKMirror est un site indépendant. RiotDroid n'est lié ni à l'un ni à l'autre, ne vérifie pas ce fichier et n'est pas responsable de ce qu'il contient ni de ses conséquences. »

## 2. Android à l'avance

La fenêtre des comptes lance `riotdroid.exe prechauffe` (commande cachée). Ce programme prend la place du RiotDroid ouvert (`instance.lock`), prépare la caméra, démarre Android, puis attend un compte. Cliquer sur « Ouvrir » lui transmet le compte par le passage de relais qui existe déjà.

Écarté : `riotdroid start`. Il démarre Android sans la caméra, et rien ne l'éteindrait.

- **Quand :** à l'ouverture de la fenêtre (sauf si un raccourci ouvre déjà un compte), quand le réglage est remis, et après chaque suppression, installation, caméra ou préparation terminée. **Pas** après la fermeture de Riot Mobile : redémarrer Android à ce moment ralentirait une partie qui commence.
- **Arrêt :** l'entrée standard du programme est un tube tenu par la fenêtre. Fenêtre fermée, plantée, ou réglage coupé : le tube se ferme, et le programme éteint Android si aucun compte n'a été demandé. Pendant le démarrage d'Android, il attend d'abord sa fin (l'éteindre en plein démarrage laisserait un émulateur orphelin).
- Un compte ouvert n'est **jamais** fermé par la fermeture de la fenêtre des comptes.
- **Échec du démarrage à l'avance :** rien n'est affiché si aucun compte n'a été demandé. « Ouvrir » essaie alors comme avant et montre l'erreur.
- **Un travail demandé pendant ce temps :** installer et supprimer attendent qu'Android soit prêt et s'en servent. Mise à jour et caméra l'éteignent d'abord, puis se font. La fenêtre affiche le travail dès le clic.
- `etat.toml` gagne les phases `prechauffage` et `pret`, sans compte. Aucune des deux ne compte comme « Riot Mobile ouvert ».
- En bas de la fenêtre : « Android se prépare… », puis « Android est prêt. ».
- **Coût :** Android garde jusqu'à 4 Go de mémoire tant que la fenêtre des comptes est ouverte. D'où le réglage.

## 3. Écran de chargement

La fenêtre de Riot Mobile s'ouvre **dès le clic**, et non plus quand tout est prêt.

- **Dessin :** fond `#15181C`, deux halos verts `#00C853` très doux qui dérivent, un téléphone au trait au centre, un arc qui tourne autour, une ligne lumineuse qui parcourt l'écran du téléphone, des points qui montent. Dessous : le nom du compte, puis l'étape. Aucun visuel de Riot Games.
- **Étapes :** « Démarrage d'Android… », « Ouverture de « Test »… », « Lancement de Riot Mobile… ». Un trait de progression avance d'un tiers par étape.
- **Fin :** fondu de 250 ms vers la première image d'Android. Le même écran couvre un changement de compte.
- **Sans saccade :** 60 images par seconde ; 30 dès que le dessin prend plus de 8 ms en moyenne. Tout dépend de l'heure, pas du nombre d'images : une image sautée ne ralentit rien. Fenêtre réduite : rien n'est dessiné.
- **Coupée :** même écran, immobile, redessiné seulement quand l'étape change ; pas de fondu.
- **Fermer pendant le chargement :** aucun compte n'est ouvert et Android s'éteint.
- Un échec ferme la fenêtre ; la fenêtre des comptes montre l'erreur, comme aujourd'hui.

## Réglages

Un bouton « Réglages » en bas de la fenêtre des comptes, avec deux cases : « Animations » et « Préparer Android à l'avance », cochées par défaut. Elles sont enregistrées dans `%APPDATA%\RiotDroid\reglages.toml` (`animations`, `prechargement`), séparé de `config.toml`, que l'utilisateur écrit à la main et que RiotDroid ne modifie jamais. Fichier absent ou illisible : tout est coché.

L'effet est immédiat, y compris pendant un chargement (l'écran relit le fichier deux fois par seconde).

## Hors du périmètre

- Télécharger Riot Mobile à la place de l'utilisateur, ou vérifier la signature du fichier.
- Animations dans la fenêtre des comptes.
- Instantanés de l'émulateur (ils feraient perdre des comptes).
