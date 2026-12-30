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
- Transpose, octave, one-finger chords, arpeggiator, layered sounds, split keyboard.
- Pitch bend with the range you want, on the wheel or knob you want.
- Drum loops you can edit step by step, from alujo to highlife, with a talking drum.
- Words and chords of each song on screen. The chords follow when you transpose.
- Order of service: put the songs in order, then go from one to the next.
- Finds the tempo of a song, from a file or from what the computer is playing.
- Metronome that can go to a separate output.
- Loads SF2 banks and VST3 instruments. VST2 is not supported.
- Records the mix and each group to WAV, exports to MP3.

## Install on Windows

Get `Selah-Setup-1.2.0.exe` from the [latest release](https://github.com/kenzoob/selah/releases/latest)
and double-click it. It asks whether you want the big sounds (860 MB to download), the shortcuts,
and where to put Selah. No administrator rights needed.

- If the connection drops, the download picks up where it stopped.
- No internet on that PC? Put [`Selah-1.1.0-banques.zip`](https://github.com/kenzoob/selah/releases/download/v1.1.0/Selah-1.1.0-banques.zip) and [`Selah-1.2.0-banques.zip`](https://github.com/kenzoob/selah/releases/download/v1.2.0/Selah-1.2.0-banques.zip) next to the setup, on a USB stick for instance. It will use them instead of downloading.
- To update, run the newer setup. It only downloads the sounds you are missing (393 MB if you already have the ones from 1.1.0).
- To remove Selah, use Windows Settings > Apps. Files you added yourself stay.

The setup is not signed, so Windows may show a blue warning: "More info", then "Run anyway".

Without the big sounds, Selah still runs with lighter built-in ones. If you'd rather not use the
setup, unzip `Selah-1.2.0-windows.zip` and both bank zips in the same folder and start `Selah.exe`.

Your songs and settings are kept in `Documents\Selah`. The user guide (French)
is in [docs](docs/mode-d-emploi.pdf).

## Build it

You need [Rust](https://rustup.rs) and a C++ compiler (Visual Studio Build
Tools on Windows).

```
cargo build --release
cargo test
```

To make the Windows setup (one file, in `target\installateur`):

```
powershell -ExecutionPolicy Bypass -File installateur\fabriquer.ps1
```

Add `-Loops <folder>` to ship your own `.wav` loops instead of the usual ones.

On Windows it is built and tested. The code is written to run on Linux and
macOS too, but nobody has tried it there yet. If you do, please open an issue
and say what happened.

## Licence

The code is under the [MIT licence](LICENSE). Selah also uses
[Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch)
(MIT), LAME for MP3 export (LGPL), and the fonts Anton and Instrument Sans
(SIL Open Font License).

The sounds have their own licences and authors: see [SOUNDS.md](SOUNDS.md).
