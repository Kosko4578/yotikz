# Yotikz

**Une couche de compatibilité qui fait tourner des jeux Xbox Series X|S sur PC Windows, en
traduisant à la volée les appels système de la console, ses commandes graphiques et ses
shaders pour Windows et Direct3D 12.**

> **Uniquement des jeux obtenus légalement.** Ce dépôt ne contient aucun fichier, code ou
> élément de jeu. Il vous faut un jeu que vous possédez, extrait par vous-même de votre
> propre console. Nous ne disons pas où trouver des jeux, et les messages qui en demandent
> sont supprimés. Yotikz n'est ni affilié ni approuvé par Microsoft, NVIDIA, AMD ou un
> développeur ou éditeur de jeux.

[Télécharger](https://github.com/Kosko4578/yotikz/releases/latest) ·
[Signaler un problème](https://github.com/Kosko4578/yotikz/issues/new/choose) ·
[Idées et questions](https://github.com/Kosko4578/yotikz/discussions) ·
[Contribuer](CONTRIBUTING.md) ·
[Tous les réglages](docs/reference.md) ·
[Read in English](README.md)

## Pensé pour les PC moyens

Les couches de traduction comme celle-ci sont rares, et les quelques-unes qui existent sont
réglées pour des PC haut de gamme : 32 Go de RAM, cartes graphiques de 12 à 16 Go,
processeurs de 8 cœurs et plus. Sur un PC de jeu ordinaire, elles manquent de mémoire,
se figent plusieurs secondes quand le monde se charge, ou affichent des objets sans texture.

**Yotikz est l'un des très rares projets faits pour les PC que la plupart des gens ont** :
une carte graphique de 8 Go comme une RTX 4060, 16 Go de RAM et un processeur 6 cœurs.
Chaque réglage par défaut a été mesuré sur un tel PC, et le lanceur les règle pour vous :

- **Mémoire vidéo gardée sous le budget de la carte** : taille des textures choisie pour les
  cartes de 8 Go, celles qui ne tiennent pas rangées dans la mémoire du PC, génération
  d'images coupée là où elle prendrait 2 Go d'une petite carte.
- **Chargement réparti sur le processeur** : un changement de scène demande 10 000
  chargements d'un coup ; Yotikz les décompresse sur les deux tiers des cœurs, pour que les
  nouveaux lieux ne restent pas en basse qualité pendant des secondes.
- **Rien n'est compilé pendant le jeu** : chaque shader et chaque pipeline est préparé avant
  le lancement, au lieu de saccades en pleine partie.
- **Léger pour le processeur en jeu** : aucun affichage par-dessus le jeu à part un petit
  compteur d'images.

Le résultat sur une RTX 4060 8 Go, un Ryzen 5 7600X et 16 Go de RAM : environ 30 à 35 images
par seconde, avec des objets détaillés dès qu'une scène apparaît. Sur le même PC, des
réglages pensés pour des PC plus puissants laissaient les textures attendre 20 à 40
secondes aux changements de scène, et les nouveaux objets en basse qualité ou blancs.

## Ce que fait Yotikz

Un jeu de console est un programme proche de Windows, fait pour une seule machine. Yotikz
lui recrée cette machine sur un PC, pièce par pièce :

| Partie | Ce que fait Yotikz |
| --- | --- |
| **Le code du jeu** | Charge le programme x86-64 du jeu et ses bibliothèques, et les exécute directement sur votre processeur : pas d'émulation du processeur. Ses imports sont reliés à nos propres implémentations. |
| **Les bibliothèques système** | Réécrit les appels système de la console pour Windows : mémoire (la mémoire unique de la console répartie entre la RAM et la mémoire vidéo du PC), threads, fichiers, chargement DirectStorage, décodage audio (XMA, Opus), entrées (manettes, clavier et souris), sauvegardes. L'accès réseau est bloqué. |
| **Le graphisme** | Traduit la variante de Direct3D 12 de la console vers le Direct3D 12 du PC : listes de commandes, tas de descripteurs, mémoire placée par adresse, copies entre la mémoire du jeu et la carte, files et barrières. |
| **Les shaders** | Traduit chaque shader du code machine du GPU de la console (instructions RDNA 2) vers DXIL, le format de shader du PC, y compris les programmes à 64 voies sur des cartes à 32 voies. Traductions et pipelines sont gardés en cache sur le disque. |
| **Upscaling et génération d'images** | Redirige les appels d'upscaling du jeu vers le DLSS de NVIDIA (ou le FSR d'AMD), et ajoute la génération d'images DLSS ou FSR quand la carte la permet. |
| **La mémoire sur les petites cartes** | Charge les textures en continu, range celles qui ne tiennent pas dans la mémoire du PC, et garde la carte sous son budget, pour que les cartes de 8 Go tournent. |
| **Le lanceur** | Prépare chaque shader et chaque pipeline avant le démarrage du jeu, pour que rien ne soit compilé pendant la partie, et choisit les réglages adaptés à votre PC. |

## Configuration requise

| | Minimum | Recommandé |
| --- | --- | --- |
| Windows | 10 ou 11, 64 bits | 11 |
| Carte graphique | NVIDIA RTX série 20 ou plus récente, avec **8 Go** de mémoire vidéo | RTX série 40 ou 50, 12 Go ou plus |
| RAM | **16 Go** | 32 Go |
| Processeur | 6 cœurs avec AVX2 | 8 cœurs ou plus |
| Stockage | SSD | SSD NVMe |
| Fichier d'échange | Géré par Windows | Géré par Windows |

Les shaders ont besoin du Shader Model 6.6 et des mesh shaders, que les cartes NVIDIA ont
depuis la série RTX 20. La génération d'images demande une RTX 40 ou plus récente, avec la
« planification GPU à accélération matérielle » activée dans Windows (Paramètres, Système,
Affichage, Graphiques).

## Démarrage rapide (sans terminal)

1. Téléchargez le dernier `yotikz-<version>-windows-x64.zip` dans les
   [Releases](https://github.com/Kosko4578/yotikz/releases/latest) et décompressez-le dans un
   dossier à part.
2. Double-cliquez sur **`lanceur.exe`**. Windows peut dire que l'éditeur est inconnu :
   choisissez *Informations complémentaires*, puis *Exécuter quand même*.
3. **La première fois seulement**, le lanceur :
   - vous demande de choisir le programme du jeu, `game_scarlett_master.exe`, dans le
     dossier de votre propre copie ;
   - affiche la configuration minimale et demande si votre PC a plus de 8 Go de mémoire
     vidéo et plus de 16 Go de RAM, pour choisir la qualité (HIGH ou MEDIUM) ;
   - télécharge les fichiers DLSS depuis le GitHub de NVIDIA, en vérifiant leur signature.
4. Une **fenêtre de préparation** traduit tous les shaders et construit tous les pipelines.
   La première fois, c'est long (des dizaines de minutes sur un processeur 6 cœurs) ;
   ensuite, quelques secondes, jusqu'à une mise à jour de Yotikz ou du pilote graphique.
   Laissez-la finir : *Jouer maintenant* la saute, et le jeu saccade alors pendant qu'il
   compile.
5. Le jeu démarre. **F1** ouvre le menu des réglages. Le nombre d'images par seconde
   s'affiche en petit, en blanc, en haut à gauche (F1, *FPS AT THE TOP*, pour le retirer).

Vos réglages, journaux, cache de shaders et sauvegardes sont dans `%LOCALAPPDATA%\yotikz`
(collez ce chemin dans la barre d'adresse de l'Explorateur).

## Réglages

Le lanceur écrit son choix une fois ; vous pouvez ensuite tout changer dans le menu **F1**,
ou dans `%LOCALAPPDATA%\yotikz\yotikz-settings.txt` (une ligne `NOM=VALEUR` par réglage).

| Préréglage | Pour | Ce qu'il règle |
| --- | --- | --- |
| **MEDIUM** | 8 Go de mémoire vidéo ou 16 Go de RAM | Profil Series S en 1280x720 avec DLSS Qualité, textures LOW, sans génération d'images, chargement sur les deux tiers du processeur |
| **HIGH** | Plus de 8 Go de mémoire vidéo et plus de 16 Go de RAM | Profil Series X en 1080p affiché en 1440p avec DLSS Qualité, textures MEDIUM |

[docs/reference.md](docs/reference.md) (en anglais) explique chaque ligne du menu F1 et
chaque réglage `YOTIKZ_`, avec ce qu'il coûte.

## En cas de problème

1. Lisez [docs/troubleshooting.md](docs/troubleshooting.md).
2. Cherchez dans les [issues](https://github.com/Kosko4578/yotikz/issues?q=is%3Aissue) ; si
   votre problème y est, ajoutez-y vos journaux.
3. Sinon, [ouvrez une issue](https://github.com/Kosko4578/yotikz/issues/new/choose) avec le
   modèle qui convient, et joignez les deux journaux :
   - le journal de jeu : le plus récent `yotikz-play-*.log` dans `%LOCALAPPDATA%\yotikz\logs\` ;
   - le journal du lanceur : `%LOCALAPPDATA%\yotikz\logs\lanceur.log`.

Vérifiez que les journaux ne contiennent pas votre nom d'utilisateur Windows avant de les
publier. Ne joignez jamais de fichiers du jeu ni de vidéos.

## Compiler depuis le code source

Il vous faut [Rust](https://rustup.rs) (la version est fixée dans `rust-toolchain.toml`)
et les Visual Studio Build Tools avec *Développement Desktop en C++*.

```powershell
git clone https://github.com/Kosko4578/yotikz
cd yotikz
cargo build --release -p yotikz -p lanceur
```

`target\release\` contient alors `yotikz.exe` (la couche) et `lanceur.exe` (le lanceur) ;
gardez-les côte à côte. Une compilation complète prend 10 à 30 minutes.

Avant de committer, `cargo xtask install-hooks` installe une vérification qui refuse tout
fichier de jeu (voir [docs/asset-policy.md](docs/asset-policy.md)).

## Aider le projet

Tout le monde peut aider, pas seulement les programmeurs :

- **Testez** une version ou une pull request sur votre PC et racontez ce que vous avez vu
  dans les [Discussions](https://github.com/Kosko4578/yotikz/discussions).
- **Signalez** plantages, défauts graphiques et scènes lentes dans les
  [Issues](https://github.com/Kosko4578/yotikz/issues/new/choose), un problème par issue.
- **Proposez** des améliorations dans la catégorie *Ideas* des Discussions.
- **Envoyez du code** par une pull request : lisez d'abord [CONTRIBUTING.md](CONTRIBUTING.md).

Merci de respecter le [code de conduite](CODE_OF_CONDUCT.md). Les problèmes de sécurité
passent par [SECURITY.md](SECURITY.md), pas par des issues publiques.

## Crédits et licence

Yotikz est un fork de [Darner](https://git.gtahub.st/TrustNo1/Darner), de TrustNo1 et ses
contributeurs, lui-même issu de VIctory de Marvisak et des forks qui ont suivi ;
[CREDITS.md](CREDITS.md) les cite. Leur travail forme l'essentiel de ce programme.

Yotikz est un logiciel libre sous **licence publique générale GNU, version 3 ou
ultérieure** ([LICENSE](LICENSE)) : vous pouvez l'utiliser, l'étudier, le partager et le
modifier, et ce que vous partagez doit rester sous la même licence, avec son code source.

Les fichiers DLSS de NVIDIA et FidelityFX d'AMD ne font pas partie de ce dépôt et ne sont
pas redistribués : le lanceur et `yotikz get-dlss` / `yotikz get-fsr` les téléchargent
depuis les GitHub de NVIDIA et d'AMD, sous leurs licences.
