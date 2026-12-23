# Démarrage rapide, Android réduit et réglages appliqués aussitôt — conception

## But

1. Ouvrir Riot Mobile le plus vite possible.
2. Ne garder d'Android que ce dont Riot Mobile a besoin, prouvé par des essais.
3. Appliquer un réglage aussitôt quand c'est possible, au plus tard à la fermeture d'Android.

## Où part le temps

Mesuré le 23/12/2026 : Riot Mobile met 10,5 à 13 s à se lancer, une fois Android prêt. Le reste (démarrage d'Android, bascule sur le compte, attente d'Internet) n'a pas été chronométré étape par étape. Constaté dans le code :

- Android démarre toujours à froid (`-no-snapshot`).
- RiotDroid ne regarde si Android est prêt que toutes les 2 s, et si le compte est ouvert que toutes les secondes.
- La liste des applis à désactiver est relue deux fois à chaque ouverture ; Riot Mobile est lancé par `monkey`, un outil de test.
- `config.ini` (mémoire, cœurs, écran) n'est écrit que par `setup` : un appareil déjà créé ne reçoit jamais de nouveau réglage.

## Mise en veille d'Android

À la fermeture, l'état d'Android est enregistré (instantané `riotdroid`) ; à l'ouverture suivante, il est repris au lieu de redémarrer. Google annonce une reprise jusqu'à 10 fois plus rapide qu'un démarrage à froid.

Reprendre un instantané remet aussi le disque dans l'état enregistré. Un instantané ancien effacerait donc des connexions récentes. D'où ces règles :

- **Un instantané ne sert qu'une fois.** Sa marque (`veille.toml`) est supprimée avant de lancer l'émulateur, et écrite seulement après une fermeture complète réussie. Après un plantage, une coupure ou Ctrl+C : démarrage à froid sur le disque à jour.
- **Il ne sert que si rien n'a changé** : arguments de l'émulateur, version de l'émulateur, `config.ini`, liste des applis désactivées.
- **Un échec ne bloque jamais** : reprise ratée → un seul essai à froid. Enregistrement raté → prochaine ouverture à froid.
- **Supprimer un compte supprime l'instantané**, qui contient encore ses données.
- Émulateur 37.3.10 au moins (avant : images noires après reprise sous Windows). Plus ancien : démarrage à froid, et « Réparer Android » le met à jour.
- Vulkan est désactivé (`-feature -Vulkan`) : les instantanés ne le permettent pas.
- Rendu logiciel (`swiftshader_indirect`) : pas de mise en veille, Google la dit peu fiable.
- Case « Mise en veille d'Android » dans Réglages, Android (clé `veille`, cochée par défaut).

L'enregistrement se fait fenêtre déjà fermée. Il occupe sur le disque jusqu'à la taille de la mémoire d'Android.

## Android réduit

L'image n'est pas remplacée : changer d'image imposerait de recréer l'appareil, donc de perdre les comptes. Les images de test allégées de Google (ATD) coupent en plus l'interface système et le rendu par la carte graphique. On désactive donc des applis de l'image actuelle, ce qui est réversible (`pm enable`).

- **Candidates** : toutes les applis système actives, sauf la liste protégée.
- **Protégées** : `android`, interface système, réglages et leurs fournisseurs, WebView, Chrome (connexion Riot), clavier, permissions, installateur de paquets, réseau, `shell`, services Google.
- **Essai automatique** : on désactive tout, on redémarre à froid, on ouvre le compte. En cas d'échec, on coupe la liste en deux jusqu'à trouver les applis nécessaires. Réussi = Internet validé, « Foundation is now running » en moins de 15 s, aucun plantage de Riot Mobile.
- **Essai à la main**, avant de retenir la liste : connexion Riot, QR code, saisie et collage, messages, son profil, changement de compte.
- **Sur une copie de l'appareil**, jamais sur les vrais comptes.
- **Services Google** : essayés à part. Gardés par défaut, même si Riot Mobile s'ouvre sans eux, car les notifications en dépendent ; les retirer demande un accord explicite.
- La liste retenue est écrite dans le programme. L'essai automatique ne tourne jamais chez les utilisateurs.

Aucune protection de Riot Mobile n'est contournée ni modifiée.

## Règle de mesure

Un changement de performance n'est gardé que si la médiane de 5 ouvertures baisse d'au moins 5 % et que les 5 réussissent. Sinon il est retiré.

## Application des réglages

| Réglage | Quand |
| --- | --- |
| Zone filmée, image à l'endroit, Animations, mises à jour | Aussitôt, compte ouvert compris |
| Caméra, carte graphique, veille, dossier, ports, appareil | Au prochain démarrage d'Android, donc au plus tard après sa fermeture |
| Attente maximale, nom de l'application | À la prochaine ouverture, sans redémarrer Android |

- Compte ouvert : un bouton « Redémarrer Android maintenant » ferme Riot Mobile et rouvre le même compte avec les nouveaux réglages. Sans clic, ils s'appliquent après la fermeture.
- `config.ini` est remis à jour à chaque démarrage à froid.
- La zone filmée en direct change l'assistant de la caméra : l'utilisateur doit accepter une fois « Mettre à jour la caméra » (droits administrateur).
