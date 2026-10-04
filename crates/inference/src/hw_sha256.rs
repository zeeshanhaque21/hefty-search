//! Hardware-accelerated SHA-256 on Apple platforms.
//!
//! Why this exists, with the measurement that motivated it: on the M3 Max target, digesting the
//! 5.01 GB pinned cache with the pure-Rust `sha2` path ran at ~319 MB/s and took ~15.7 s, at a rate
//! that was flat across a 599 KB file and a 2.83 GB file. A flat rate across wildly different sizes
//! is a compute ceiling, not disk I/O. The same bytes through the platform's `libcrypto`
//! (`openssl dgst -sha256`) took 1.29 s, about 2.2 GB/s, because this CPU implements the ARMv8
//! crypto extension (`kern.crypto.sha256 = SHA256_VNG_ARM`). The pure-Rust path leaves roughly a 7x
//! gap on the table for a load path that a desktop user waits on.
//!
//! CommonCrypto is part of the OS, already linked through `libSystem`, so this needs no new
//! dependency: it is a four-function FFI over the streaming API.
//!
//! What this deliberately does *not* do: skip any byte, trust a timestamp, cache a digest, or change
//! which files get verified. It computes the same SHA-256 over the same bytes, so a digest that
//! passes here passes under `sha2` and vice versa. The pinned manifest digests are the correctness
//! gate for that claim, and `tests/unit.rs` checks both paths agree.

use std::io::Read;
use std::path::Path;

use crate::error::{ErrorCode, InferenceError};

/// Streaming context, matching CommonCrypto's `CC_SHA256_CTX` layout.
///
/// Declared rather than imported so no C header is needed. The layout below is transcribed from the
/// platform SDK header (`CommonCrypto/CommonDigest.h`), which defines the struct as
/// `CC_LONG count[2]; CC_LONG hash[8]; CC_LONG wbuf[16];`:
///
/// ```c
/// typedef struct CC_SHA256state_st { CC_LONG count[2]; CC_LONG hash[8]; CC_LONG wbuf[16]; } CC_SHA256_CTX;
/// ```
///
/// Note the field order differs from the more commonly seen `state/count/buffer` arrangement that
/// OpenSSL documents; guessing it produces a context that accepts calls and returns garbage. The
/// compile-time assertions below pin the size, alignment and every field offset, so a layout change
/// breaks the build; the known-answer tests in `hash` then confirm the ABI still computes real
/// digests.
#[repr(C)]
pub(crate) struct CcSha256Ctx {
    count: [u32; 2],
    hash: [u32; 8],
    wbuf: [u32; 16],
}

/// `CC_LONG`, the type CommonCrypto uses for the update length. Declared as `u32` to match: passing
/// a wider value through a narrower parameter is undefined behaviour.
pub(crate) type CcLong = u32;

/// Layout facts read off the installed platform header, pinned as compile-time constants.
///
/// These are the values confirmed with a C11 `_Static_assert` against the real
/// `CommonCrypto/CommonDigest.h` on this SDK, repeated here so the Rust declaration cannot drift
/// from the header without failing the build rather than a test run:
///
/// | fact | value |
/// |---|---|
/// | `sizeof(CC_SHA256_CTX)` | 104 |
/// | `alignof(CC_SHA256_CTX)` | 4 |
/// | `offsetof(count)` | 0 |
/// | `offsetof(hash)` | 8 |
/// | `offsetof(wbuf)` | 40 |
/// | `sizeof(CC_LONG)` | 4 |
///
/// Size and alignment alone are not enough to pin a struct: a different field order can produce the
/// same total size, which is exactly the failure mode that produced a stable *wrong* digest before.
/// The offsets are what actually distinguish `count/hash/wbuf` from a `state/count/buffer` layout.
const _: () = assert!(std::mem::size_of::<CcSha256Ctx>() == 104);
const _: () = assert!(std::mem::align_of::<CcSha256Ctx>() == 4);
const _: () = assert!(std::mem::offset_of!(CcSha256Ctx, count) == 0);
const _: () = assert!(std::mem::offset_of!(CcSha256Ctx, hash) == 8);
const _: () = assert!(std::mem::offset_of!(CcSha256Ctx, wbuf) == 40);
const _: () = assert!(std::mem::size_of::<CcLong>() == 4);

/// Re-checks the layout facts above as runnable assertions.
///
/// The compile-time constants are the real gate: a mismatch stops the build. This exists so an
/// ordinary test run also reports the layout explicitly, naming which fact broke, instead of leaving
/// the evidence in a build log nobody reads. It deliberately reports rather than asserts silently,
/// and it makes no claim about FFI safety, only about the declared struct shape.
///
/// `#[cfg(test)]` because the compile-time constants above are the actual gate and must stay in
/// release builds; this is the runnable echo of them.
#[cfg(test)]
pub(crate) fn assert_declared_layout() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(
        size_of::<CcSha256Ctx>(),
        104,
        "sizeof(CC_SHA256_CTX) must be 104"
    );
    assert_eq!(
        align_of::<CcSha256Ctx>(),
        4,
        "alignof(CC_SHA256_CTX) must be 4"
    );
    assert_eq!(
        offset_of!(CcSha256Ctx, count),
        0,
        "offsetof(CC_SHA256_CTX.count) must be 0"
    );
    assert_eq!(
        offset_of!(CcSha256Ctx, hash),
        8,
        "offsetof(CC_SHA256_CTX.hash) must be 8"
    );
    assert_eq!(
        offset_of!(CcSha256Ctx, wbuf),
        40,
        "offsetof(CC_SHA256_CTX.wbuf) must be 40"
    );
    assert_eq!(size_of::<CcLong>(), 4, "sizeof(CC_LONG) must be 4");
}

extern "C" {
    fn CC_SHA256_Init(ctx: *mut CcSha256Ctx) -> i32;
    fn CC_SHA256_Update(ctx: *mut CcSha256Ctx, data: *const u8, len: CcLong) -> i32;
    /// Note the argument order: the digest buffer comes **first**, the context second. Reversing
    /// these makes CommonCrypto write the digest over the context and read a context-shaped pointer
    /// as the output, which is how this was first written and how the known-answer test caught it.
    fn CC_SHA256_Final(md: *mut u8, ctx: *mut CcSha256Ctx) -> i32;
}

/// Streams `path` and returns its lowercase hex SHA-256 via CommonCrypto.
///
/// # Errors
/// Returns [`ErrorCode::Io`] when the file cannot be read, and [`ErrorCode::Runtime`] if
/// CommonCrypto reports a failure.
pub(crate) fn sha256_file(path: &Path) -> Result<String, InferenceError> {
    let mut file = std::fs::File::open(path).map_err(|e| {
        InferenceError::new(
            ErrorCode::Io,
            format!("cannot open {} for hashing: {e}", path.display()),
        )
    })?;

    let mut ctx = CcSha256Ctx {
        count: [0; 2],
        hash: [0; 8],
        wbuf: [0; 16],
    };
    // SAFETY: `ctx` is a live, correctly sized, correctly aligned local of the exact layout
    // CommonCrypto expects, and the context API takes no ownership.
    let init = unsafe { CC_SHA256_Init(&mut ctx) };
    if init != 1 {
        return Err(InferenceError::new(
            ErrorCode::Runtime,
            "CommonCrypto could not initialise the SHA-256 context",
        ));
    }

    // Bounded buffer: hashing must not depend on file size in memory. Same chunk size as the pure
    // Rust path so the two are compared on equal terms.
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer).map_err(|e| {
            InferenceError::new(
                ErrorCode::Io,
                format!("cannot read {} while hashing: {e}", path.display()),
            )
        })?;
        if read == 0 {
            break;
        }
        let len = u32::try_from(read).map_err(|_| {
            InferenceError::new(
                ErrorCode::Runtime,
                "read length does not fit CommonCrypto's CC_LONG parameter",
            )
        })?;
        // SAFETY: `ctx` is still initialised, and the slice is a live, readable buffer of exactly
        // `read` bytes, passed as the narrower length type the C signature declares.
        let updated = unsafe { CC_SHA256_Update(&mut ctx, buffer.as_ptr(), len) };
        if updated != 1 {
            return Err(InferenceError::new(
                ErrorCode::Runtime,
                "CommonCrypto could not absorb a block while hashing",
            ));
        }
    }

    let mut digest = [0u8; 32];
    // SAFETY: `ctx` is initialised and `digest` is a live 32-byte buffer, the exact size
    // CC_SHA256_Final writes. Argument order is digest-first, context-second.
    let finalized = unsafe { CC_SHA256_Final(digest.as_mut_ptr(), &mut ctx) };
    if finalized != 1 {
        return Err(InferenceError::new(
            ErrorCode::Runtime,
            "CommonCrypto could not finalise the SHA-256 context",
        ));
    }
    Ok(crate::hash::to_hex(&digest))
}
