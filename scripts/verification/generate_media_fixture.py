"""Generate one annotated local speech/video fixture with already-installed tools."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess


TRANSCRIPT = (
    "Invoice Arctic four eight two one. "
    "The total is two hundred forty six dollars and eighty cents. "
    "The delivery contains a blue office chair."
)


def run(command: list[str], timeout: int = 90) -> None:
    result = subprocess.run(["rtk", "proxy", *command], capture_output=True, text=True, timeout=timeout)
    if result.returncode:
        raise SystemExit(f"Command failed ({result.returncode}): {command[0]}\n{result.stderr[-2000:]}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=Path(".local/media-fixture"))
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    output = args.output.resolve()
    if not output.is_relative_to(root):
        parser.error("Output must stay inside this project/worktree.")
    if output.exists() and any(output.iterdir()):
        parser.error("Refusing to overwrite existing fixture output.")
    for tool in ["say", "ffmpeg", "ffprobe"]:
        if not shutil.which(tool):
            parser.error(f"Required installed fixture-generation tool unavailable: {tool}")
    photo = root / ".local/fixtures/library/visual-003.jpg"
    distractor = root / ".local/fixtures/library/visual-002.png"
    if not photo.is_file() or not distractor.is_file():
        parser.error("Generate the core fixtures and download the documented NASA photo first.")
    output.mkdir(parents=True)
    speech = output / "speech.aiff"
    audio = output / "audio-001.wav"
    video = output / "clip-001.mp4"
    run(["say", "-v", "Samantha", "-r", "145", "-o", str(speech), TRANSCRIPT], timeout=45)
    run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin", "-i", str(speech), "-ar", "16000", "-ac", "1", str(audio)])
    probe = subprocess.run(
        ["rtk", "proxy", "ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "json", str(audio)],
        check=True, capture_output=True, text=True, timeout=15,
    )
    duration = max(14.0, float(json.loads(probe.stdout)["format"]["duration"]) + 1.0)
    second = duration - 6.0
    filters = (
        "[0:v]scale=720:720:force_original_aspect_ratio=decrease,pad=720:720:(ow-iw)/2:(oh-ih)/2,setsar=1[v0];"
        "[1:v]scale=720:720:force_original_aspect_ratio=decrease,pad=720:720:(ow-iw)/2:(oh-ih)/2,setsar=1[v1];"
        "[v0][v1]concat=n=2:v=1:a=0,format=yuv420p[v]"
    )
    run([
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin",
        "-loop", "1", "-framerate", "10", "-t", "6", "-i", str(photo),
        "-loop", "1", "-framerate", "10", "-t", str(second), "-i", str(distractor),
        "-i", str(audio), "-filter_complex", filters,
        "-map", "[v]", "-map", "2:a", "-map_metadata", "-1",
        "-c:v", "h264_videotoolbox", "-b:v", "1M", "-c:a", "aac",
        "-t", str(duration), "-movflags", "+faststart", str(video),
    ])
    validation = subprocess.run(
        ["rtk", "proxy", "ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", str(video)],
        check=True, capture_output=True, text=True, timeout=15,
    )
    metadata = json.loads(validation.stdout)
    types = {stream["codec_type"] for stream in metadata["streams"]}
    if not {"video", "audio"}.issubset(types):
        raise SystemExit("Generated media is missing a video or audio stream.")
    run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin", "-ss", "2", "-i", str(video), "-frames:v", "1", str(output / "frame-2s.png")])
    manifest = {
        "source": "Original local narration plus documented NASA photo and original geometric image.",
        "transcript": TRANSCRIPT,
        "durationSeconds": float(metadata["format"]["duration"]),
        "visualSegments": [
            {"startSeconds": 0, "endSeconds": 6, "query": "a blue planet viewed from space with swirling white clouds"},
            {"startSeconds": 6, "endSeconds": duration, "query": "a blue square on a white background"},
        ],
        "sha256": {file.name: hashlib.sha256(file.read_bytes()).hexdigest() for file in [audio, video]},
        "validatedStreams": sorted(types),
        "limits": "Generation/codec validation only; ASR, indexing, search, and timestamped native preview remain unverified.",
    }
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"output": str(output.relative_to(root)), "durationSeconds": manifest["durationSeconds"], "streams": sorted(types)}))


if __name__ == "__main__":
    main()
