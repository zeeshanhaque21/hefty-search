# Media fixture baseline

Date: 2026-10-04.

## Executed

`rtk proxy python3 scripts/verification/generate_media_fixture.py --output .local/media-fixture`

Result: generated a 14-second MP4 with audio and video streams and a mono 16 kHz WAV.
Narration is original fictional invoice text synthesized locally using the installed Samantha voice.
Frames zero through six seconds show the documented NASA Apollo 17 Earth photo.
Frames six through fourteen seconds show the original blue-square distractor.
The extracted frame at two seconds was visually inspected and displays the expected Earth scene.
File hashes, the exact transcript, and segment annotations are recorded in the ignored .local/media-fixture/manifest.json.

## Limits

This is generation and codec validation, not an app end-to-end pass.
Transcription quality, scene retrieval, timestamps, app previews, and offline behavior remain unverified.
The installed FFmpeg was used only to produce fixture files and is not packaged or selected as the app's runtime dependency.
No personal content, Hefty application resources, or proprietary model weights are included in the fixture.
