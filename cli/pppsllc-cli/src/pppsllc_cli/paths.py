"""Shared output-path handling for commands that write a file next to their input."""

from pathlib import Path

from pppsllc_cli.errors import ToolboxError


def resolve_output(input_path: Path, default_name: str, out: Path | None) -> Path:
    """Pick the output path: DEFAULT_NAME next to the input, or under/at --out."""
    if out is None:
        output = input_path.with_name(default_name)
    elif out.is_dir():
        output = out / default_name
    else:
        output = out
    if output.resolve() == input_path.resolve():
        raise ToolboxError("Input and output are the same file; pick another name.")
    return output


def ensure_writable(output: Path, force: bool) -> None:
    """Refuse to overwrite an existing output without --force; create the parent dir."""
    if output.exists() and not force:
        raise ToolboxError(f"{output} already exists (use --force to overwrite).")
    output.parent.mkdir(parents=True, exist_ok=True)
