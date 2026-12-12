# PPPSLLC Mozart

Make music: build beats and songs from drums, synths and samples.
It is a minimal FL Studio style DAW (digital audio workstation), written in Rust, and one of the [desktop apps](../README.md) by PPPSLLC, so it looks and works like PPPSLLC Kubrick next to it.
It opens with a demo song: press Space to play it.

## Features

- Channel rack with a 16 step sequencer per channel, mute, pan, volume and mixer routing.
- Piano roll: draw, move, resize and delete notes, rectangle select, velocity lane, snap, ghost notes, copy and paste, quantize.
- Playlist: paint patterns onto tracks, move and resize clips (patterns repeat inside longer clips), mute tracks.
- Pattern and song modes, tempo, swing and a metronome.
- Instruments:
  - Synth: 3 oscillators with unison, a 12/24 dB filter, two envelopes, LFO, mono legato with glide.
  - Raw has two wavetable oscillators, up to 16 voices each, FM, a sub, noise and built-in stereo effects.
  - FM synth: 4 operators, 8 algorithms, feedback.
  - Pluck: Karplus-Strong string.
  - Kick, snare, hi-hat and clap drum synths.
  - Sampler for WAV files.
  - Presets for the synth, Raw, FM synth and pluck.
- Mixer with 15 inserts and a master: fader, pan, mute, solo, meters, and drive, EQ, filter, compressor, chorus, delay, reverb and limiter on every track.
- Browser for instruments, projects and sample folders; drag WAV files onto channels.
- Undo and redo, save and open projects (JSON), export the song to WAV.
- Play the selected channel from the computer keyboard (Z S X D C ... and Q 2 W 3 E ...).

## Raw

Add **Raw** to the channel rack and double-click its name.
Use the arrows beside the preset menu to audition patches while playing.
Try **Festival Lead** for a melody, **Future Bass / Lift** for held chords or **Dubstep / Maw** for low notes.

- **Sound** sets the two wavetable positions, unison, tuning, and filter.
  Turn **FM B→A** up to use B to change A’s tone, even with B’s level at zero.
  Enable **Mono** and overlap notes to hear the glide.
- **Noise** blends the pitched sound into noise.
  At 100% only noise plays.
  Drop a WAV from the browser on **Drop WAV here** to loop it as the noise source.
  Keep the WAV in place because the project saves its path.
- **Motion** lets you draw a repeating curve and choose a tempo division or a free rate in Hz.
  **Scan** moves the two wavetable positions in opposite directions and **Pump** changes the volume.
  Set **Env** on the Sound tab to hear the filter envelope.
- **Effects** controls distortion, three-band compression, chorus, ping-pong delay and reverb for this channel.

## Recording audio

In Song mode, move the playhead to where you want the take to start.
Click **Rec…** and choose your microphone or audio interface.
For a multichannel device, choose a single mono input or stereo inputs 1 and 2.
Click **Start Recording** to begin, or **Cancel** to leave without recording.
Starting from Pattern mode switches to Song mode and records from the beginning.
Press **Space** or click **Stop Recording** to put the take on the first empty, unmuted playlist track.
If all tracks are in use, Mozart adds a track.

Each take plays through the master as a pattern backed by a WAV file.
Keep the WAV files in `pppsllc-mozart/Recordings` in your music folder because the project stores their paths.

## Running

The easiest way is a download from the releases page: see the [desktop README](../README.md#download).

With Nix, from `desktop/`:

```sh
nix run .#pppsllc-mozart        # from the repository root: nix run ./desktop#pppsllc-mozart
```

Or in the development shell:

```sh
nix develop
cargo run --release -p pppsllc-mozart
```

A project file can be given as an argument: `cargo run --release -p pppsllc-mozart -- song.json`.
Audio goes to the default output device through ALSA (PipeWire works through its ALSA plugin).

## Using it

| Key or mouse | Does |
| --- | --- |
| Space | Play or stop |
| F6 / F7 / F8 / F9 | Channel rack, piano roll, browser, mixer |
| Left click | Draw a note or clip; drag to move, drag the right edge to resize |
| Right click | Delete (drag to delete several) |
| Ctrl + drag | Rectangle select |
| Ctrl + wheel | Zoom |
| Double click a channel | Open its instrument |
| Ctrl + Z / Ctrl + Y | Undo / redo |
| F1 | All shortcuts |

Songs are saved to `pppsllc-mozart` in your music folder (`~/Music/pppsllc-mozart`) by default.
They are pretty-printed JSON, and a save replaces the file in one step, so a crash never leaves half a song.

## How it works

- `src/project.rs` is the song as plain data: channels, patterns, playlist and mixer.
- `src/audio/` is the audio engine.
  It runs in the cpal callback, never blocks and does not allocate after start.
  The GUI sends it a copy of the project after every edit through a bounded channel, and the engine sends the old copy back to be freed on the GUI thread.
  Notes start on the exact sample.
- `src/ui/` is the egui interface.
  Every frame it compares the project with the previous frame to record undo steps and to send changes to the engine.

Run the tests with `cargo test -p pppsllc-mozart`.
They render the demo song and every instrument offline and check timing, levels and that voices stop.
