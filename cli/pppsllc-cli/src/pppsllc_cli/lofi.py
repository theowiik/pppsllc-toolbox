"""Degrade an audio file on purpose: mono, bit-crushed, muffled, low-bitrate mp3.

Optionally shifts the pitch on the way through, for a chipmunk or demon-voice take."""

from pathlib import Path

from pppsllc_cli import paths
from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.ffmpeg import run_ffmpeg

# mp3 only supports a fixed set of sample rates; pick from the low end.
_SAMPLE_RATES = [16000, 11025, 8000]

# What a folder run picks up. Video is left out: pointed at one file the command happily
# rips its audio, but sweeping a folder shouldn't silently turn everyone's videos into mp3s.
AUDIO_SUFFIXES = frozenset(
    {"mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "opus", "wma", "aiff", "aif", "alac"}
)
# What this command writes: lofi.<name>.mp3. The prefix leads so the output of a run sorts
# together and filters with one glob. A folder run skips files that already match, or a second
# pass would degrade its own output into lofi.lofi.song.mp3 - and the third would be silence.
OUTPUT_PREFIX = "lofi."
OUTPUT_SUFFIX = ".mp3"

# Pitch shifting runs at a fixed working rate so the ratio is known without probing the input:
# asetrate reinterprets the samples at a different rate (which moves pitch and speed together),
# aresample puts the rate back, and atempo undoes the speed change so only the pitch moved.
_PITCH_RATE = 44100
# One octave either way, which also keeps 1/ratio inside the 0.5-2.0 a single atempo accepts.
MAX_SEMITONES = 12


def is_output_name(name: str) -> bool:
    """Whether NAME looks like something an earlier lofi run wrote."""
    lowered = name.lower()
    return lowered.startswith(OUTPUT_PREFIX) and lowered.endswith(OUTPUT_SUFFIX)


def degradation(intensity: int) -> tuple[int, int, int]:
    """Map intensity 1-10 to (sample rate Hz, crusher bits, mp3 bitrate kbps)."""
    if not 1 <= intensity <= 10:
        raise ToolboxError("Intensity must be between 1 and 10.")
    t = (intensity - 1) / 9
    rate = _SAMPLE_RATES[min(int(t * 3), 2)]
    bits = round(8 - t * 5)  # 8-bit down to 3-bit
    bitrate = round(48 - t * 40)  # 48 kbps down to 8 kbps
    return rate, bits, bitrate


def pitch_filters(semitones: float) -> list[str]:
    """The filters that shift pitch by SEMITONES, leaving the duration alone."""
    if not -MAX_SEMITONES <= semitones <= MAX_SEMITONES:
        raise ToolboxError(
            f"Pitch must be between -{MAX_SEMITONES} and {MAX_SEMITONES} semitones."
        )
    if not semitones:
        return []
    ratio = 2 ** (semitones / 12)
    return [
        f"aresample={_PITCH_RATE}",
        f"asetrate={round(_PITCH_RATE * ratio)}",
        f"aresample={_PITCH_RATE}",
        f"atempo={1 / ratio:.6f}",
    ]


def resolve_output(input_path: Path, out: Path | None) -> Path:
    return paths.resolve_output(
        input_path, f"{OUTPUT_PREFIX}{input_path.stem}{OUTPUT_SUFFIX}", out
    )


def find_audio(directory: Path, recursive: bool = False) -> list[Path]:
    """Every audio file in DIRECTORY, sorted, minus anything this command already wrote."""
    entries = directory.rglob("*") if recursive else directory.glob("*")
    return sorted(
        path for path in entries
        if path.is_file()
        and path.suffix.lstrip(".").lower() in AUDIO_SUFFIXES
        and not is_output_name(path.name)
    )


def collect_inputs(input_path: Path, recursive: bool = False) -> list[Path]:
    """The files a run covers: INPUT_PATH itself, or every audio file inside it."""
    if not input_path.is_dir():
        return [input_path]
    found = find_audio(input_path, recursive)
    if not found:
        deep = "" if recursive else " (use --recursive to look in subfolders)"
        raise ToolboxError(f"No audio files to degrade in {input_path}{deep}.")
    return found


def lofi(
    input_path: Path,
    out: Path | None = None,
    intensity: int = 7,
    pitch: float = 0,
    force: bool = False,
) -> Path:
    rate, bits, bitrate = degradation(intensity)
    # Pitch first, so the crush artifacts land at the final pitch instead of being shifted too.
    filter_chain = pitch_filters(pitch)
    output = resolve_output(input_path, out)
    paths.ensure_writable(output, force)
    filters = ",".join(
        [
            *filter_chain,
            "highpass=f=250",  # gut the low end, like a tiny busted speaker
            f"lowpass=f={round(rate * 0.45)}",  # keep the cutoff under the new Nyquist
            f"acrusher=bits={bits}:mode=log:aa=0.5",
        ]
    )
    run_ffmpeg(
        [
            "-i", str(input_path),
            "-vn",
            "-af", filters,
            "-ac", "1",
            "-ar", str(rate),
            "-b:a", f"{bitrate}k",
            "-y", str(output),
        ]
    )
    return output
