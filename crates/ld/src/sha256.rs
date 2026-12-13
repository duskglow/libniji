//! SHA-256 (FIPS 180-4, *Secure Hash Standard*, sections 4.1.2, 4.2.2, 5.1.1, 5.3.3 and 6.2) of a
//! short message held in memory: the collision-resistant hash that names a trust report's file
//! version (D-X.271). It runs only after a file was refused, never on a normal load.

/// FIPS 180-4 4.2.2: the first 32 bits of the fractional parts of the cube roots of the first
/// 64 primes.
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// FIPS 180-4 5.3.3: the initial hash value.
const H0: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];

/// FIPS 180-4 6.2.2: one 64-byte block into the hash value `h`. The schedule is a window of 16
/// words holding W(t)..W(t+15) at round t, so every round reads its word at the window's start.
fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 16];
    for (wi, c) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *wi = u32::from_be_bytes(*c);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
    for k in K {
        let big_s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = hh.wrapping_add(big_s1).wrapping_add(ch).wrapping_add(k).wrapping_add(w[0]);
        let big_s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        (hh, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(big_s0.wrapping_add(maj)));
        let s0 = w[1].rotate_right(7) ^ w[1].rotate_right(18) ^ w[1].wrapping_shr(3);
        let s1 = w[14].rotate_right(17) ^ w[14].rotate_right(19) ^ w[14].wrapping_shr(10);
        let next = w[0].wrapping_add(s0).wrapping_add(w[9]).wrapping_add(s1);
        w.rotate_left(1);
        w[15] = next;
    }
    for (hi, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
        *hi = hi.wrapping_add(v);
    }
}

/// The SHA-256 digest of `msg` (FIPS 180-4 5.1.1 padding: a one bit, zeros, the length in bits).
pub fn sha256(msg: &[u8]) -> [u8; 32] {
    let mut h = H0;
    let (blocks, rest) = msg.as_chunks::<64>();
    for b in blocks {
        compress(&mut h, b);
    }
    // The tail is the rest, 0x80, and the 64-bit length: one block, or two when the rest leaves
    // fewer than 9 bytes.
    let mut tail = [0u8; 128];
    for (t, &b) in tail.iter_mut().zip(rest.iter().chain([0x80u8].iter())) {
        *t = b;
    }
    let (len_at, n) = if rest.len() < 56 { (56, 1) } else { (120, 2) };
    let bits = u64::try_from(msg.len()).unwrap_or(0).wrapping_mul(8);
    if let Some(l) = tail.get_mut(len_at..).and_then(|s| s.first_chunk_mut::<8>()) {
        *l = bits.to_be_bytes();
    }
    for b in tail.as_chunks::<64>().0.iter().take(n) {
        compress(&mut h, b);
    }
    let mut out = [0u8; 32];
    for (o, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *o = v.to_be_bytes();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(d: &[u8]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// no spec clause (FIPS 180-4; the digests are those of coreutils' sha256sum for the same
    /// bytes): one-block and two-block tails, a full block, and a full block plus a tail.
    #[test]
    fn digests_match_sha256sum() {
        let cases: [(&[u8], &str); 6] = [
            (b"", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
            (b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            (b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"),
            (&[b'a'; 55], "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"),
            (&[b'a'; 64], "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"),
            (&[b'a'; 130], "1e3c4f4750c8c29bbfa9ced317788176b156d342e57f7777f62fd7221a44312f"),
        ];
        for (m, want) in cases {
            assert_eq!(hex(&sha256(m)), want, "{} bytes", m.len());
        }
    }
}
