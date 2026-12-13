//! The sign-up challenge the backend gives the app instead of a captcha: find a nonce so that
//! sha256("<challenge>:<nonce>") starts with `bits` zero bits. About a second for one account; a lot of computing for
//! a bot that wants thousands.

use sha2::{Digest, Sha256};

/// More than this would take minutes: a backend asking for it is refused instead of waited on.
pub const MAX_BITS: u32 = 28;

/// The nonce for `challenge`, or None when it asks for more than [`MAX_BITS`].
pub fn solve(challenge: &str, bits: u32) -> Option<u64> {
    if bits > MAX_BITS {
        return None;
    }
    let prefix = Sha256::new().chain_update(challenge.as_bytes()).chain_update(b":");
    let mut digits = [0u8; 20];
    (0u64..).find(|nonce| {
        let mut hasher = prefix.clone();
        hasher.update(decimal(*nonce, &mut digits));
        zero_bits(&hasher.finalize()) >= bits
    })
}

/// `n` in decimal, written into `buffer` without allocating (this runs millions of times).
fn decimal(mut n: u64, buffer: &mut [u8; 20]) -> &[u8] {
    let mut at = buffer.len();
    loop {
        at -= 1;
        buffer[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            return &buffer[at..];
        }
    }
}

fn zero_bits(digest: &[u8]) -> u32 {
    let mut bits = 0;
    for byte in digest {
        if *byte != 0 {
            return bits + byte.leading_zeros();
        }
        bits += 8;
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_nonce_the_backend_accepts() {
        let nonce = solve("abc123", 12).unwrap();
        let digest = Sha256::digest(format!("abc123:{nonce}").as_bytes());
        assert!(zero_bits(&digest) >= 12);
        // The same rule as the backend's zeroBits (work.ts): 0x01 is 7 zero bits, 0x00 0x3a is 10.
        assert_eq!(zero_bits(&[0x01, 0xff]), 7);
        assert_eq!(zero_bits(&[0x00, 0x3a]), 10);
        assert_eq!(solve("abc123", MAX_BITS + 1), None);
        let mut buffer = [0u8; 20];
        assert_eq!(decimal(0, &mut buffer), b"0");
        assert_eq!(decimal(1907, &mut buffer), b"1907");
        assert_eq!(decimal(u64::MAX, &mut buffer), u64::MAX.to_string().as_bytes());
    }
}
