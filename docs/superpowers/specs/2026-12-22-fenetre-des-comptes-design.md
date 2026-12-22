# Fenêtre des comptes

## But

Ouvrir RiotDroid et choisir son compte à la souris, sans terminal. Aujourd'hui, le raccourci du bureau ouvre une console avec un menu à taper.

## Choix de NickNqck (22/12/2026)

- La fenêtre des comptes **reste ouverte à côté** de Riot Mobile. Cliquer sur un autre compte fait basculer la fenêtre Riot Mobile déjà ouverte.
- On peut aussi y **ajouter** un compte, en **supprimer** un, **installer Riot Mobile** depuis un fichier et **mettre RiotDroid à jour**.
- Les raccourcis de chaque compte (« RiotDroid - Test ») s'ouvrent aussi **sans terminal**.

## Hors du périmètre

- Les commandes `riotdroid …` et le menu du terminal restent, inchangés.
- Pas de réglages (`config.toml`), d'image de profil, d'ordre des comptes, d'icône près de l'horloge ni de démarrage avec Windows.
- Aucun logo ni visuel de Riot Games.

## Approches

1. **Un second programme sans console, `riotdroidw.exe` (retenu).** Il affiche la fenêtre et lance `riotdroid.exe` sans console. Changer de compte réutilise le passage de relais existant (`instance.rs`). Coût : l'installateur, la mise à jour et la publication portent deux programmes.
2. Un seul programme sans console : les commandes tapées dans un terminal n'afficheraient plus rien correctement.
3. Un seul programme qui cache sa console : la fenêtre noire apparaît quand même un instant, et Windows Terminal ne se laisse pas cacher de façon fiable.

Rien n'est encore publié : le format de `version.toml` peut changer sans casser personne. La fenêtre doit donc entrer dans la **1.0.0**, avant l'étiquette.

Bibliothèque : `egui` 0.38 (`eframe`, rendu OpenGL), Rust 1.95 au minimum. Vérifié par un essai jetable : compile pour Windows, fenêtre ouverte sous Wine sans console, `--version` lisible par redirection, boutons testables sans écran (`egui_kittest`).

## Ce qu'on voit

Fenêtre « RiotDroid — Comptes », 420 × 560, 360 × 420 au minimum, redimensionnable.

```
+-- RiotDroid — Comptes ----------- _ [] X +
| RiotDroid 1.1.0 est disponible.          |
|              [Mettre à jour] [Plus tard] |
|                                          |
| Tes comptes                              |
| +--------------------------------------+ |
| | Test            Ouvert    [Afficher] | |
| +--------------------------------------+ |
| | Test2                [Ouvrir]  [...] | |
| +--------------------------------------+ |
| + Ajouter un compte                      |
|                                          |
| Installer Riot Mobile…            1.0.0  |
+------------------------------------------+
```

- **Couleurs :** fond `#15181C`, carte `#1E2328`, texte `#E8EAED`, texte secondaire `#9AA3AD`, vert `#00C853` (celui du cadre de la caméra) pour le compte ouvert et le bouton principal, rouge `#E5484D` pour supprimer et les erreurs. Toujours sombre.
- **Une ligne par compte**, dans l'ordre du registre. Un nom trop long est coupé par « … » ; la liste défile. Double-cliquer sur la ligne équivaut au bouton.
- **État d'une ligne :** rien ; « Démarrage… » ; « Ouverture… » ; « Ouvert » (avec un point vert) ; « Fermeture… ». Le bouton du compte ouvert devient « Afficher » et ramène Riot Mobile au premier plan.
- **« … »** contient seulement « Supprimer ».
- **Aucun compte :** « Aucun compte pour l'instant. » et le champ d'ajout déjà ouvert.

### Ajouter

Le champ « Nom du compte » s'ouvre sous la liste, avec « Créer et ouvrir » et « Annuler ». L'erreur de nom s'affiche pendant la saisie (textes actuels de `check_new_name`), jamais pour un champ vide. Entrée valide, Échap annule. Le compte est créé puis ouvert, comme par le menu du terminal.

### Supprimer

La ligne est remplacée par : « Supprimer « Test » et toutes ses données ? C'est définitif. Retape son nom pour confirmer. », un champ, « Supprimer » (actif seulement si le nom est exact, casse comprise) et « Annuler ». RiotDroid démarre Android pour le faire : « Suppression de « Test »… (une à deux minutes) ».

### Installer Riot Mobile

Ouvre la fenêtre Windows de choix du fichier, puis « Installation de Riot Mobile… (quelques minutes) ». Si l'ouverture d'un compte échoue parce que Riot Mobile manque, le message est « Riot Mobile n'est pas encore installé. » avec ce bouton.

### Mettre à jour

Recherche à l'ouverture, en arrière-plan, si `maj = true` et si la copie vient de l'installateur. Une version refusée (« Plus tard », enregistré dans `maj.toml` comme aujourd'hui) n'est plus proposée en bandeau, mais « 1.0.0 → 1.1.0 » reste cliquable en bas. Après la mise à jour, la fenêtre se rouvre toute seule. Sans réseau, rien n'est affiché.

### Android pas encore prêt

À la place de la liste : « Android n'est pas encore installé. RiotDroid va télécharger environ 10 Go. Une fenêtre noire s'ouvrira : lis les licences de Google et réponds-y toi-même. » et « Préparer Android ». C'est le **seul** cas où un terminal s'ouvre, car les licences se lisent et s'acceptent à la main (règle du projet). La liste apparaît quand c'est fini.

### Caméra

Si elle est absente ou dépassée (et `camera = true`), une ligne discrète : « La caméra (scan du QR code) n'est pas installée. [Installer] » ou « La caméra a changé. [Mettre à jour] ». Sans terminal, la question actuelle n'aurait plus d'endroit où s'afficher.

### Erreurs

Un encadré rouge au-dessus de la liste, avec le texte complet et « OK ».

## Ce qui est permis quand

| Situation | Ouvrir, ajouter | Supprimer, installer, mettre à jour, caméra |
|---|---|---|
| Rien d'ouvert | oui | oui |
| Riot Mobile ouvert ou en train de s'ouvrir | oui (bascule) | non : « Ferme d'abord Riot Mobile. » |
| Suppression, installation, mise à jour ou caméra en cours | non | non |
| Android pas prêt | non | non |

## Comment ça marche

- **`etat.toml`**, à côté de `instance.toml` : le `riotdroid.exe` ouvert y écrit où il en est (phase, compte, message). La fenêtre le lit deux fois par seconde, donc elle suit aussi un RiotDroid lancé depuis un terminal.
- Ce fichier peut rester après un arrêt brutal : une phase active n'est crue que si `instance.lock` est tenu. Le verrou n'est essayé **que si** le fichier annonce une phase active : l'essayer sans raison pourrait gêner un RiotDroid qui démarre.
- **Sortie des programmes lancés dans un fichier temporaire, jamais dans un tube :** si la fenêtre se ferme, un tube cassé ferait planter Riot Mobile.
- **Fermer la fenêtre des comptes ne ferme pas Riot Mobile.** Une suppression, une installation ou une mise à jour en cours se termine aussi.
- **Une seule fenêtre des comptes** (`fenetre.lock`). Une seconde ouverture ramène la première au premier plan, après avoir lancé le compte demandé par le raccourci.
- `riotdroidw.exe --compte <nom>` ouvre la fenêtre et le compte. Compte inconnu : la fenêtre l'indique et n'ouvre rien.
- Si OpenGL manque, une boîte de message Windows : « La fenêtre de RiotDroid n'a pas pu s'ouvrir : <cause>. Tu peux utiliser la commande « riotdroid » dans un terminal. »

## Mise à jour à deux programmes

- `version.toml` gagne `fenetre_sha256` et `fenetre_taille`.
- Les deux programmes sont téléchargés, vérifiés et essayés avant tout remplacement. `riotdroidw.exe` est remplacé d'abord, `riotdroid.exe` en dernier : une coupure entre les deux laisse l'ancienne version annoncée, donc la mise à jour est reproposée.
- Si le second remplacement échoue, le premier est annulé.
- Pendant ce court mélange, un `riotdroidw` récent doit marcher avec un `riotdroid` de la version d'avant : une phase inconnue dans `etat.toml` est lue comme « Démarrage… ».
- Les comptes et `config.toml` ne sont jamais modifiés.

## À vérifier sous Windows, avec NickNqck

Listé à la fin du plan.
