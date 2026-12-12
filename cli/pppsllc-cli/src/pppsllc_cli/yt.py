"""Download audio/video from YouTube (or any other yt-dlp supported site)."""

from pathlib import Path
from typing import Any

from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.ffmpeg import require_ffmpeg

OUTTMPL = "%(title)s.%(ext)s"


def mp3_opts(out_dir: Path) -> dict[str, Any]:
    return {
        "format": "bestaudio/best",
        "outtmpl": str(out_dir / OUTTMPL),
        "postprocessors": [
            {"key": "FFmpegExtractAudio", "preferredcodec": "mp3", "preferredquality": "0"}
        ],
    }


def mp4_opts(out_dir: Path, max_height: int) -> dict[str, Any]:
    # Prefer native h264/mp4 streams; otherwise take the best streams available
    # and let ffmpeg merge them into an mp4 container.
    fmt = (
        f"bestvideo[ext=mp4][height<={max_height}]+bestaudio[ext=m4a]"
        f"/best[ext=mp4][height<={max_height}]"
        f"/bestvideo[height<={max_height}]+bestaudio"
        f"/best"
    )
    return {
        "format": fmt,
        "merge_output_format": "mp4",
        "outtmpl": str(out_dir / OUTTMPL),
    }


def download(url: str, opts: dict[str, Any]) -> None:
    require_ffmpeg()
    import yt_dlp  # deferred: importing yt_dlp is slow

    try:
        with yt_dlp.YoutubeDL(opts) as ydl:
            ydl.download([url])
    except yt_dlp.utils.DownloadError as exc:
        raise ToolboxError(str(exc)) from exc
