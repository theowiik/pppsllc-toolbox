"""Degrade an audio file on purpose: mono, bit-crushed, muffled, low-bitrate mp3."""

from pathlib import Path

from peter_cli import paths
from peter_cli.errors import ToolboxError
from peter_cli.ffmpeg import run_ffmpeg

# mp3 only supports a fixed set of sample rates; pick from the low end.
_SAMPLE_RATES = [16000, 11025, 8000]


def degradation(intensity: int) -> tuple[int, int, int]:
    """Map intensity 1-10 to (sample rate Hz, crusher bits, mp3 bitrate kbps)."""
    if not 1 <= intensity <= 10:
        raise ToolboxError("Intensity must be between 1 and 10.")
    t = (intensity - 1) / 9
    rate = _SAMPLE_RATES[min(int(t * 3), 2)]
    bits = round(8 - t * 5)  # 8-bit down to 3-bit
    bitrate = round(48 - t * 40)  # 48 kbps down to 8 kbps
    return rate, bits, bitrate


def resolve_output(input_path: Path, out: Path | None) -> Path:
    return paths.resolve_output(input_path, f"{input_path.stem}.lofi.mp3", out)


def lofi(
    input_path: Path, out: Path | None = None, intensity: int = 7, force: bool = False
) -> Path:
    rate, bits, bitrate = degradation(intensity)
    output = resolve_output(input_path, out)
    paths.ensure_writable(output, force)
    filters = ",".join(
        [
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
