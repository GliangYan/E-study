//! Random values for identifiers and secrets.
//!
//! Everything here comes from the operating system's cryptographic generator
//! (through `rand`'s thread-local generator). Nothing here is reproducible,
//! so nothing here belongs in a deterministic test.

/// `bytes` random bytes, as lowercase hex: two characters per byte. Only
/// `[0-9a-f]`, so the result is safe inside a cookie value, a Redis key or a
/// URL.
pub fn hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    fill(&mut buffer);
    buffer.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A fixed-size random buffer, for callers that want to hash or compare the
/// bytes themselves.
pub fn secret<const N: usize>() -> [u8; N] {
    let mut buffer = [0u8; N];
    fill(&mut buffer);
    buffer
}

fn fill(buffer: &mut [u8]) {
    // The thread generator is a cryptographically secure one and reseeds
    // itself from the operating system; it cannot fail.
    rand::fill(buffer);
}
