# Selah

[Version française](README.fr.md)

Selah is a desktop app for playing keys live at church. Press a number from 1
to 8 and your keyboard changes sound: grand piano for the verse, brass for the
chorus, strings for the prayer. Notes you are holding finish on the old sound.

I wanted something simple to play with at church, on my own PC.

![Selah's play screen](docs/screenshot.png)

The interface is in French.

## What it does

- Eight sounds on keys 1 to 8, or on the buttons of your MIDI keyboard. Each song can have its own eight.
- Songs on F1 to F10, each with its tempo, key, loops and pad. A new song comes in on the next bar.
- Loops that follow the tempo and the key. You can add your own files.
- Held ambient pads, in the key of the song.
- Transpose, octave, one-finger chords, layered sounds, split keyboard.
- Finds the tempo of a song, from a file or from what the computer is playing.
- Metronome that can go to a separate output.
- Loads SF2 banks and VST3 instruments. VST2 is not supported.
- Records the mix and each group to WAV, exports to MP3.

## Install on Windows

1. Get `Selah-1.1.0-windows.zip` from the [latest release](https://github.com/kenzoob/selah/releases/latest) and unzip it.
2. Get `Selah-1.1.0-banques.zip` and unzip it in the same folder, so that `Banques` sits next to `Selah.exe`.
3. Start `Selah.exe`.

Without the banks, Selah still runs with lighter built-in sounds. Windows may
show a warning at first launch because the app is not signed.

Your songs and settings are kept in `Documents\Selah`. The user guide (French)
is in [docs](docs/mode-d-emploi.pdf).

## Build it

You need [Rust](https://rustup.rs) and a C++ compiler (Visual Studio Build
Tools on Windows).

```
cargo build --release
cargo test
```

On Windows it is built and tested. The code is written to run on Linux and
macOS too, but nobody has tried it there yet. If you do, please open an issue
and say what happened.

## Licence

The code is under the [MIT licence](LICENSE). Selah also uses
[Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch)
(MIT), LAME for MP3 export (LGPL), and the fonts Anton and Instrument Sans
(SIL Open Font License).

The sounds have their own licences and authors: see [SOUNDS.md](SOUNDS.md).
