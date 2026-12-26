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
- Transposition, octave, accords à un doigt, sons superposés, clavier coupé en deux.
- Trouve le tempo d'une chanson, depuis un fichier ou depuis ce que joue le PC.
- Un métronome qui peut sortir à part.
- Lit les banques SF2 et les instruments VST3. Les VST2 ne sont pas lus.
- Enregistre le mélange et chaque groupe en WAV, exporte en MP3.

## Installer sur Windows

1. Prends `Selah-1.1.0-windows.zip` dans la [dernière version](https://github.com/kenzoob/selah/releases/latest) et décompresse-le.
2. Prends `Selah-1.1.0-banques.zip` et décompresse-le dans le même dossier : `Banques` doit être à côté de `Selah.exe`.
3. Lance `Selah.exe`.

Sans les banques, Selah marche quand même, avec des sons plus légers. Windows
peut afficher un avertissement au premier lancement, parce que le logiciel
n'est pas signé.

Tes louanges et tes réglages sont dans `Documents\Selah`. Le mode d'emploi est
dans [docs](docs/mode-d-emploi.pdf).

## Le construire

Il faut [Rust](https://rustup.rs) et un compilateur C++ (Visual Studio Build
Tools sur Windows).

```
cargo build --release
cargo test
```

Il est construit et testé sur Windows. Le code est prévu pour Linux et macOS,
mais personne ne l'a encore essayé dessus. Si tu le fais, ouvre une issue et
raconte ce qui s'est passé.

## Licence

Le code est sous [licence MIT](LICENSE). Selah utilise aussi
[Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch)
(MIT), LAME pour l'export MP3 (LGPL), et les polices Anton et Instrument Sans
(SIL Open Font License).

Les sons ont leurs propres auteurs et licences : voir [SOUNDS.md](SOUNDS.md).
