//! Real-fixture acceptance over the validated ORIGINAL media fixture.
//!
//! These tests decode actual bytes with real `ffprobe`, `ffmpeg` and
//! `whisper-cli` binaries. Nothing here is mocked, and the manifest transcript
//! is used strictly as ground truth to score the recognizer: it is never fed
//! into the engine as if it were extraction output.
//!
//! Run with:
//!
//! ```text
//! cargo test --manifest-path crates/media/Cargo.toml --test real_fixture -- --nocapture
//! ```
//!
//! The tests skip themselves when the fixture, the tools, or the pinned model are
//! absent, so a checkout without them still compiles and passes. A skip is
//! reported as a skip, never as a pass that implies recognition happened.

use std::path::{Path, PathBuf};
use std::process::Command;

use hefty_media::{
    CancellationToken, FrameFormat, MediaBounds, MediaEngine, MediaEngineConfig, MediaError,
};

/// Repository root, resolved from this file rather than from the caller's cwd.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate lives two levels below the repo root")
        .to_path_buf()
}

fn fixture_dir() -> PathBuf {
    repo_root().join(".local/media-fixture")
}

fn audio_fixture() -> PathBuf {
    fixture_dir().join("audio-001.wav")
}

fn video_fixture() -> PathBuf {
    fixture_dir().join("clip-001.mp4")
}

/// Published digest of `ggml-base.en.bin`, from the Hugging Face LFS pointer.
const PINNED_MODEL_SHA256: &str =
    "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002";

fn model_path() -> PathBuf {
    repo_root().join(".local/media-extraction/models/ggml-base.en.bin")
}

fn scratch_dir() -> PathBuf {
    repo_root().join(".local/media-extraction/tmp/test-scratch")
}

/// Whether a bare program name resolves on PATH.
fn tool_available(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

/// Skip reason when the real acceptance environment is not present.
fn skip_reason() -> Option<String> {
    for tool in ["ffprobe", "ffmpeg", "whisper-cli"] {
        if !tool_available(tool) {
            return Some(format!("{tool} is not on PATH"));
        }
    }
    if !audio_fixture().is_file() || !video_fixture().is_file() {
        return Some("the media fixture is absent".to_owned());
    }
    let model = model_path();
    if !model.is_file() {
        return Some("ggml-base.en.bin is not downloaded".to_owned());
    }
    None
}

fn engine(frame_interval_seconds: f64) -> MediaEngine {
    let config = MediaEngineConfig::new(scratch_dir(), model_path())
        .with_asr_model_sha256(PINNED_MODEL_SHA256)
        .with_frame_sampling(frame_interval_seconds, FrameFormat::Jpeg);
    MediaEngine::new(config)
}

/// Engine that retains frames in a caller-owned directory, so a caller could
/// actually embed them after the call returns.
fn engine_retaining_frames(frame_interval_seconds: f64, frames_dir: &Path) -> MediaEngine {
    let config = MediaEngineConfig::new(scratch_dir(), model_path())
        .with_asr_model_sha256(PINNED_MODEL_SHA256)
        .with_frame_sampling(frame_interval_seconds, FrameFormat::Jpeg)
        .with_frame_output_dir(frames_dir);
    MediaEngine::new(config)
}

/// The default configuration, with no frame output directory configured.
///
/// This is the shape a caller gets if they never call
/// [`hefty_media::MediaEngineConfig::with_frame_output_dir`]. It must still hand
/// back frames the caller can actually read.
fn default_engine() -> MediaEngine {
    MediaEngine::new(MediaEngineConfig::new(scratch_dir(), model_path()))
}

/// Ground-truth transcript from the fixture manifest. Scoring reference only.
const GROUND_TRUTH: &str = "Invoice Arctic four eight two one. The total is two hundred forty six dollars and eighty cents. The delivery contains a blue office chair.";

/// Ground-truth spoken amount, in several spellings a recognizer may produce.
const AMOUNT_VARIANTS: [&str; 6] = [
    "246.80",
    "$246.80",
    "246 80",
    "two hundred forty six",
    "two four six",
    "two hundred and forty six",
];

fn normalize_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Levenshtein distance over word tokens.
fn word_distance(reference: &[String], hypothesis: &[String]) -> usize {
    let mut previous: Vec<usize> = (0..=hypothesis.len()).collect();
    for (i, ref_word) in reference.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, hyp_word) in hypothesis.iter().enumerate() {
            let substitution = previous[j] + usize::from(ref_word != hyp_word);
            // Deletion and insertion each cost one; only substitution may cost zero.
            let deletion = previous[j + 1] + 1;
            let insertion = current[j] + 1;
            current.push(deletion.min(insertion).min(substitution));
        }
        previous = current;
    }
    previous[hypothesis.len()]
}

#[test]
fn real_audio_fixture_is_transcribed_with_correct_phrases_and_ordered_timestamps() {
    let Some(reason) = skip_reason() else {
        let cancel = CancellationToken::new();
        let extraction = engine(4.0)
            .extract_audio(&audio_fixture(), &cancel)
            .expect("real audio transcription");

        let lowercase = extraction.text.to_lowercase();

        // The fixture's own identity is proven by digest, not by filename.
        assert_eq!(extraction.source.file_name, "audio-001.wav");
        assert_eq!(
            extraction.source.sha256,
            "2e28f2fe15df224a57ec45bcdb55a21af731b2ab7ca799c6d80b333029d9b32e"
        );

        // The model that actually ran is named by digest.
        assert_eq!(extraction.model.name, "ggml-base.en.bin");
        assert_eq!(extraction.model.sha256, PINNED_MODEL_SHA256);

        assert!(
            !extraction.segments.is_empty(),
            "recognizer returned no segments"
        );

        // Timestamps are finite, ordered, non-empty, and inside the fixture.
        let mut previous_end = f64::NEG_INFINITY;
        for segment in &extraction.segments {
            assert!(segment.start_seconds.is_finite(), "non-finite start");
            assert!(segment.end_seconds.is_finite(), "non-finite end");
            assert!(
                segment.end_seconds > segment.start_seconds,
                "reversed segment"
            );
            assert!(
                segment.start_seconds >= previous_end - 1e-6,
                "segments overlap or regress"
            );
            assert!(
                segment.end_seconds <= 14.0,
                "segment exceeds the fixture duration"
            );
            assert!(!segment.text.trim().is_empty(), "blank segment survived");
            previous_end = segment.end_seconds;
        }

        // Required spoken content, matched against real recognizer output.
        assert!(
            lowercase.contains("blue office chair"),
            "expected 'blue office chair' in transcript: {}",
            extraction.text
        );
        assert!(
            lowercase.contains("invoice") && lowercase.contains("arctic"),
            "expected 'invoice' and 'arctic': {}",
            extraction.text
        );
        assert!(
            AMOUNT_VARIANTS
                .iter()
                .any(|variant| lowercase.contains(variant)),
            "expected the spoken amount in any known spelling: {}",
            extraction.text
        );

        // Measured quality, reported honestly against ground truth.
        let reference = normalize_words(GROUND_TRUTH);
        let hypothesis = normalize_words(&extraction.text);
        let errors = word_distance(&reference, &hypothesis);
        let wer = errors as f64 / reference.len() as f64;
        println!(
            "MEASURED raw WER = {wer:.4} ({errors}/{} words)",
            reference.len()
        );
        println!("RECOGNIZED: {}", extraction.text);
        for segment in &extraction.segments {
            println!(
                "  SEGMENT {:.2}-{:.2} {}",
                segment.start_seconds, segment.end_seconds, segment.text
            );
        }
        assert!(
            wer <= 0.55,
            "raw word error rate {wer:.4} exceeds the accepted band for this fixture"
        );
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

#[test]
fn real_video_fixture_yields_frames_at_actual_presentation_times() {
    let Some(reason) = skip_reason() else {
        let cancel = CancellationToken::new();
        // 2s cadence so both visual segments get sampled inside their windows.
        let frames_dir =
            std::env::temp_dir().join(format!("hefty-media-frames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&frames_dir);
        let extraction = engine_retaining_frames(2.0, &frames_dir)
            .extract_video(&video_fixture(), &cancel)
            .expect("real video extraction");

        assert_eq!(
            extraction.source.sha256,
            "3c8d688a9db70144313d013ce0f7500a92c891bbf77f9d150564130d03a0e973"
        );
        assert_eq!(extraction.width, Some(720));
        assert_eq!(extraction.height, Some(720));
        assert!(!extraction.frames.is_empty(), "no frames were sampled");

        // Times ascend, sit on the 10 fps grid, and stay inside the duration.
        let mut previous = f64::NEG_INFINITY;
        for frame in &extraction.frames {
            assert!(frame.byte_len > 0, "frame {} is empty", frame.index);
            assert!(
                frame.path.is_file(),
                "retained frame {} missing on disk",
                frame.index
            );
            // The retained bytes must match the size the result reports.
            assert_eq!(
                std::fs::metadata(&frame.path).expect("stat frame").len(),
                frame.byte_len
            );
            assert!(
                frame.timestamp_seconds > previous,
                "frame times are not ascending"
            );
            assert!(frame.timestamp_seconds >= 0.0 && frame.timestamp_seconds < 14.0);
            // 10 fps grid: the timestamp must be an exact multiple of 0.1 s.
            let on_grid = frame.timestamp_seconds * 10.0;
            assert!(
                (on_grid - on_grid.round()).abs() < 1e-6,
                "timestamp off the frame grid"
            );
            previous = frame.timestamp_seconds;
        }

        // Both documented visual windows are represented.
        let in_nasa_window = extraction
            .frames
            .iter()
            .any(|f| (0.0..6.0).contains(&f.timestamp_seconds));
        let in_geometric_window = extraction
            .frames
            .iter()
            .any(|f| (6.0..14.0).contains(&f.timestamp_seconds));
        assert!(in_nasa_window, "no frame sampled in the 0-6s visual window");
        assert!(
            in_geometric_window,
            "no frame sampled in the 6-14s visual window"
        );

        // Speech in the clip's audio track is transcribed with real positions.
        let audio = extraction
            .audio
            .as_ref()
            .expect("clip audio track was skipped");
        assert!(audio.text.to_lowercase().contains("blue office chair"));
        for segment in &audio.segments {
            assert!(segment.end_seconds <= 14.0);
        }
        println!(
            "FRAMES: {:?}",
            extraction
                .frames
                .iter()
                .map(|f| (f.index, f.timestamp_seconds, f.byte_len))
                .collect::<Vec<_>>()
        );
        println!("CLIP TRANSCRIPT: {}", audio.text);
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

#[test]
fn a_pinned_model_digest_mismatch_refuses_to_transcribe() {
    let Some(reason) = skip_reason() else {
        let config = MediaEngineConfig::new(scratch_dir(), model_path())
            .with_asr_model_sha256("00".repeat(32));
        let err = MediaEngine::new(config)
            .extract_audio(&audio_fixture(), &CancellationToken::new())
            .expect_err("a wrong digest must not produce a transcript");
        assert_eq!(err.code(), "media/model_verification_failed");
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

#[test]
fn an_absent_model_is_reported_never_substituted() {
    let Some(reason) = skip_reason() else {
        let config = MediaEngineConfig::new(scratch_dir(), scratch_dir().join("absent-model.bin"));
        let err = MediaEngine::new(config)
            .extract_audio(&audio_fixture(), &CancellationToken::new())
            .expect_err("an absent model must not produce a transcript");
        assert_eq!(err.code(), "media/model_missing");
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

#[test]
fn cancellation_stops_a_real_run_and_leaves_no_scratch() {
    let Some(reason) = skip_reason() else {
        let cancel = CancellationToken::new();
        cancel.cancel();
        // A private scratch root, so concurrently running tests cannot be
        // mistaken for leftovers of this cancelled run.
        let private_scratch = scratch_dir().join("cancel-scratch");
        let config = MediaEngineConfig::new(&private_scratch, model_path());
        let err = MediaEngine::new(config)
            .extract_video(&video_fixture(), &cancel)
            .expect_err("a cancelled run must not return results");
        assert_eq!(err.code(), "media/cancelled");

        let scratch = private_scratch;
        if scratch.is_dir() {
            let leftovers: Vec<_> = std::fs::read_dir(&scratch)
                .expect("read scratch")
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("run-"))
                .collect();
            assert!(
                leftovers.is_empty(),
                "cancelled run left {} scratch dirs",
                leftovers.len()
            );
        }
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

/// Regression: the default configuration used to hand back frame paths that had
/// already been deleted, so a caller could never embed what it was given.
#[test]
fn default_config_returns_frames_that_are_readable_after_the_call_returns() {
    let Some(reason) = skip_reason() else {
        let result = default_engine()
            .extract_video(&video_fixture(), &CancellationToken::new())
            .expect("default-config video extraction");

        assert!(!result.frames.is_empty(), "no frames were sampled");
        for frame in &result.frames {
            assert!(
                frame.path.is_file(),
                "default config handed back a dangling frame path: {}",
                frame.file_name
            );
            // The bytes must be readable now, not merely stat-able.
            let bytes = std::fs::read(&frame.path).expect("read frame while result is alive");
            assert_eq!(bytes.len() as u64, frame.byte_len);
        }
        // Decodable image data, not an empty placeholder.
        let first = std::fs::read(&result.frames[0].path).expect("read first frame");
        assert!(
            first.len() > 1000,
            "frame 0 is implausibly small: {}",
            first.len()
        );
        // JPEG SOI marker, proving this is a real encoded frame.
        assert_eq!(&first[..2], &[0xff, 0xd8], "frame 0 is not JPEG data");

        println!(
            "DEFAULT-CONFIG FRAMES READABLE: {} frames",
            result.frames.len()
        );
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

/// The frames must live while the result is alive and vanish once it is dropped.
#[test]
fn owned_frames_are_removed_when_the_result_is_dropped() {
    let Some(reason) = skip_reason() else {
        let paths: Vec<_> = {
            let result = default_engine()
                .extract_video(&video_fixture(), &CancellationToken::new())
                .expect("default-config video extraction");
            let paths: Vec<_> = result.frames.iter().map(|f| f.path.clone()).collect();
            for path in &paths {
                assert!(path.is_file(), "frame vanished while the result was alive");
            }
            paths
        };
        for path in &paths {
            assert!(
                !path.exists(),
                "owned frame survived the result it belonged to: {}",
                path.file_name().unwrap().to_string_lossy()
            );
        }
        println!("OWNED FRAMES CLEANED ON DROP: {} frames", paths.len());
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

/// Two runs must not share or overwrite each other's frames.
#[test]
fn consecutive_default_runs_use_separate_owned_directories() {
    let Some(reason) = skip_reason() else {
        let first = default_engine()
            .extract_video(&video_fixture(), &CancellationToken::new())
            .expect("first run");
        let second = default_engine()
            .extract_video(&video_fixture(), &CancellationToken::new())
            .expect("second run");

        let first_dirs: std::collections::BTreeSet<_> = first
            .frames
            .iter()
            .map(|f| f.path.parent().unwrap().to_path_buf())
            .collect();
        let second_dirs: std::collections::BTreeSet<_> = second
            .frames
            .iter()
            .map(|f| f.path.parent().unwrap().to_path_buf())
            .collect();
        assert_eq!(
            first_dirs.len(),
            1,
            "one run wrote frames into multiple directories"
        );
        assert_eq!(second_dirs.len(), 1);
        assert!(
            first_dirs.is_disjoint(&second_dirs),
            "two runs shared an owned frame directory"
        );
        // Both runs are readable at once, so neither clobbered the other.
        for frame in first.frames.iter().chain(second.frames.iter()) {
            assert!(frame.path.is_file());
        }
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

/// The explicit durable directory must survive the result and stay caller-owned.
#[test]
fn an_explicit_durable_frame_directory_outlives_the_result() {
    let Some(reason) = skip_reason() else {
        let durable = scratch_dir().join("durable-frames");
        let _ = std::fs::remove_dir_all(&durable);
        std::fs::create_dir_all(&durable).expect("create durable dir");

        let paths: Vec<_> = {
            let result = engine_retaining_frames(2.0, &durable)
                .extract_video(&video_fixture(), &CancellationToken::new())
                .expect("video extraction");
            assert!(!result.frames.is_empty());
            result.frames.iter().map(|f| f.path.clone()).collect()
        };

        for path in &paths {
            assert!(
                path.is_file(),
                "durable frame was cleaned up: {}",
                path.display()
            );
            assert_eq!(
                path.parent().unwrap(),
                durable.as_path(),
                "frame escaped the caller's durable directory"
            );
        }
        let _ = std::fs::remove_dir_all(&durable);
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

/// A dropped result must never remove a durable directory or its neighbours.
#[test]
fn dropping_a_result_never_removes_the_durable_directory() {
    let Some(reason) = skip_reason() else {
        let durable = scratch_dir().join("durable-guard");
        let _ = std::fs::remove_dir_all(&durable);
        std::fs::create_dir_all(&durable).expect("create durable dir");
        let bystander = durable.join("unrelated.txt");
        std::fs::write(&bystander, b"not ours").expect("write bystander");

        {
            let _ = engine_retaining_frames(2.0, &durable)
                .extract_video(&video_fixture(), &CancellationToken::new())
                .expect("video extraction");
        }

        assert!(durable.is_dir(), "the durable directory itself was removed");
        assert!(
            bystander.is_file(),
            "an unrelated file inside it was removed"
        );
        let _ = std::fs::remove_dir_all(&durable);
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

#[test]
fn the_source_fixture_is_never_modified_by_a_run() {
    let Some(reason) = skip_reason() else {
        let before_audio = std::fs::read(audio_fixture()).map(|b| hefty_media_test_digest(&b));
        let before_video = std::fs::read(video_fixture()).map(|b| hefty_media_test_digest(&b));

        engine(4.0)
            .extract_video(&video_fixture(), &CancellationToken::new())
            .expect("video run");
        engine(4.0)
            .extract_audio(&audio_fixture(), &CancellationToken::new())
            .expect("audio run");

        assert_eq!(
            before_audio.unwrap(),
            std::fs::read(audio_fixture())
                .map(|b| hefty_media_test_digest(&b))
                .unwrap()
        );
        assert_eq!(
            before_video.unwrap(),
            std::fs::read(video_fixture())
                .map(|b| hefty_media_test_digest(&b))
                .unwrap()
        );
        return;
    };
    eprintln!("SKIPPED: {reason}");
}

/// Length-prefixed digest, enough to prove the bytes are unchanged without
/// pulling a hashing dependency into the test.
fn hefty_media_test_digest(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A limit that is too tight must refuse the real fixture before decoding.
#[test]
fn bounds_refuse_the_real_fixture_before_any_decode() {
    let Some(reason) = skip_reason() else {
        let bounds = MediaBounds {
            max_duration_seconds: 2.0,
            ..MediaBounds::default()
        };
        let config = MediaEngineConfig::new(scratch_dir(), model_path())
            .with_asr_model_sha256(PINNED_MODEL_SHA256)
            .with_bounds(bounds);
        let err = MediaEngine::new(config)
            .extract_video(&video_fixture(), &CancellationToken::new())
            .expect_err("an over-long fixture must be refused");
        assert_eq!(err.code(), "media/limit_exceeded");
        let _: MediaError = err;
        return;
    };
    eprintln!("SKIPPED: {reason}");
}
