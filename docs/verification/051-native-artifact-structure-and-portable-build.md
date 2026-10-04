# Native artifact structure and portable build boundary

Date: 2026-10-04.

The package owner reproduced the native link failure and selected an existing ONNX Runtime cache input through ort-sys's supported ORT_LIB_LOCATION override.
It reports the real unsigned debug app command then succeeded with Cargo offline.
No model load, GUI launch, or keychain access was part of that build.

## Portable build configuration

The first workaround put an absolute macOS cache path in a global .cargo/config.toml environment entry.
That artifact linked successfully, but the committed override broke build portability to other machines and platforms.
The owner verified the file before removal and removed the entire developer-local override.
The repo's ordinary Cargo/Tauri resolver is no longer forced to use this Mac's cache path.

An explicit scripts/build-native.py entrypoint now scopes the chosen runtime location to one unsigned macOS build subprocess.
The coordinator identified follow-up input/flag validation gaps in that helper and assigned cheap regression tests before its final build rerun.
The helper is not a cross-platform release pipeline, and no unsupported target may silently be ignored.
The final current-source build remains pending until publication ordering and helper tests settle.

The runtime cache's content-address-shaped directory name is not fresh verification of the archive's current bytes.
The cache is an existing build input for the locked ort-sys version, not an independently re-checksummed download in this task.
Cargo offline establishes no Cargo fetching for these commands; there was no whole-toolchain packet trace or network-denied app execution.

## Coordinator real artifact sample

Before running the checker regression suite, the coordinator ran scripts/native-bundle-check.py against the actual project-local app bundle.
Result: exit zero, 21 structural checks passed and zero failed.
It then ran scripts/test_native_bundle.py: exit zero, 24 checker cases passed and zero failed.
Those include negative required-probe outcomes, machine-specific dependency/rpath refusal, invalid executable names, identity and architecture controls, and minimum-OS metadata.

The real bundle is a macOS ARM64 unsigned/ad-hoc debug artifact with identifier com.zeeshanhaque.heftysearch and minimum-system metadata 11.0.
Its inspected executable has statically linked ORT and platform library paths rather than a machine-specific ONNX Runtime dylib dependency.
These are structural checks, not proof the application starts or that the declared minimum OS runs successfully.
Resources-directory presence is not a rendered frontend or scheme-registration test.
The artifact was built while publication work was active and is not claimed as an exact final-source bundle.

Required Muse review remains rate-limited.
Native rendering/playback, reference parity, OS-keychain round trip, Windows execution, host-tool bundling, signing, notarization, and whole-app acceptance remain open.
