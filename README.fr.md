# Selah

[English version](README.md)

Selah est un logiciel pour jouer du clavier en direct à l'église. Tu appuies
sur un chiffre de 1 à 8 et ton clavier change de son : grand piano pour le
couplet, fanfare pour le refrain, cordes pour la prière. Les notes que tu tiens
finissent avec l'ancien son.

Je voulais un truc simple pour jouer à l'église, sur mon PC.

![L'écran Jouer de Selah](docs/screenshot.png)

## Ce qu'il fait

- Huit sons sur les touches 1 à 8, ou sur les boutons de ton clavier MIDI. Chaque louange peut avoir les siens.
- Les louanges sur F1 à F10, avec leur tempo, leur tonalité, leurs loops et leur nappe. La suivante entre à la prochaine mesure.
- Des loops qui suivent le tempo et la tonalité. Tu peux ajouter les tiennes.
- Des nappes tenues, dans la tonalité du chant.
- Transposition, octave, accords à un doigt, arpège, sons superposés, clavier coupé en deux.
- Le pitch, avec l'amplitude que tu veux, sur la molette ou le bouton que tu veux.
- Des rythmes que tu modifies pas à pas, de l'alujo au highlife, avec un talking drum.
- Les paroles et les accords de chaque louange à l'écran. Les accords suivent la transposition.
- L'ordre du culte : tu ranges les louanges, puis tu passes de l'une à l'autre.
- Trouve le tempo d'une chanson, depuis un fichier ou depuis ce que joue le PC.
- Un métronome qui peut sortir à part.
- Lit les banques SF2 et les instruments VST3. Les VST2 ne sont pas lus.
- Enregistre le mélange et chaque groupe en WAV, exporte en MP3.

## Installer sur Windows

Prends `Selah-Setup-1.2.0.exe` dans la [dernière version](https://github.com/kenzoob/selah/releases/latest)
et double-clique dessus. Tu choisis si tu veux les grands sons (860 Mo à télécharger), les raccourcis,
et le dossier. Pas besoin d'être administrateur.

- Si la connexion coupe, le téléchargement reprend là où il s'est arrêté.
- Pas d'internet sur le PC ? Mets [`Selah-1.1.0-banques.zip`](https://github.com/kenzoob/selah/releases/download/v1.1.0/Selah-1.1.0-banques.zip) et [`Selah-1.2.0-banques.zip`](https://github.com/kenzoob/selah/releases/download/v1.2.0/Selah-1.2.0-banques.zip) à côté du setup, sur une clé USB par exemple. Il s'en sert au lieu de télécharger.
- Pour mettre à jour, lance le nouveau setup. Il ne télécharge que les sons qui te manquent (393 Mo si tu as déjà ceux de la 1.1.0).
- Pour enlever Selah : Paramètres de Windows > Applications. Les fichiers que tu as ajoutés restent.

Le setup n'est pas signé, donc Windows peut afficher un avertissement bleu : « Informations complémentaires », puis « Exécuter quand même ».

Sans les grands sons, Selah marche quand même, avec des sons plus légers. Si tu préfères te passer du
setup, décompresse `Selah-1.2.0-windows.zip` et les deux zips de banques dans le même dossier et lance `Selah.exe`.

Tes louanges et tes réglages sont dans `Documents\Selah`. Le mode d'emploi est
dans [docs](docs/mode-d-emploi.pdf).

## Le construire

Il faut [Rust](https://rustup.rs) et un compilateur C++ (Visual Studio Build
Tools sur Windows).

```
cargo build --release
cargo test
```

Pour fabriquer le setup Windows (un seul fichier, dans `target\installateur`) :

```
powershell -ExecutionPolicy Bypass -File installateur\fabriquer.ps1
```

Ajoute `-Loops <dossier>` pour y mettre tes propres loops `.wav` à la place des autres.

Il est construit et testé sur Windows. Le code est prévu pour Linux et macOS,
mais personne ne l'a encore essayé dessus. Si tu le fais, ouvre une issue et
raconte ce qui s'est passé.

## Licence

Le code est sous [licence MIT](LICENSE). Selah utilise aussi
[Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch)
(MIT), LAME pour l'export MP3 (LGPL), et les polices Anton et Instrument Sans
(SIL Open Font License).

Les sons ont leurs propres auteurs et licences : voir [SOUNDS.md](SOUNDS.md).
