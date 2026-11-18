//! Fingerprints: stable content hashes plus an optional MinHash sketch.
//!
//! M1 note: no fingerprinting happens yet (M3/M4). The algorithm version
//! constant is defined now so cache keys (M8) can reference it from day one.

/// Fingerprint/normalization algorithm version. Included in parse-cache
/// keys so an algorithm change can never serve stale results.
pub const FINGERPRINT_ALGO_VERSION: u32 = 1;

/// Minimum body tokens before a sketch is computed (M4 thresholds).
pub const MIN_SKETCH_TOKENS_DEFAULT: u32 = 20;

/// Stable content hashes of a symbol body/signature/docs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fingerprint {
    /// `blake3` over normalized body tokens (comments dropped).
    pub body_exact: [u8; 32],
    /// Token classes only: identifiers/literals erased.
    pub shape_exact: [u8; 32],
    /// Normalized signature with the symbol's own name excluded.
    pub signature_exact: [u8; 32],
    /// Normalized doc comments (empty hash when there are none).
    pub doc_exact: [u8; 32],
    /// Estimated-Jaccard sketch. `None` when `token_count < 20`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<MinHash>,
    pub token_count: u32,
}

/// 64 × 5-token-shingle MinHash over body tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinHash {
    pub values: [u64; 64],
}

impl serde::Serialize for MinHash {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq as _;
        let mut seq = s.serialize_seq(Some(64))?;
        for v in self.values {
            seq.serialize_element(&v)?;
        }
        seq.end()
    }
}

impl<'de> serde::Deserialize<'de> for MinHash {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = MinHash;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("64 u64 values")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut a: A,
            ) -> Result<MinHash, A::Error> {
                let mut values = [0u64; 64];
                for (i, v) in values.iter_mut().enumerate() {
                    *v = a
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(i, &self))?;
                }
                Ok(MinHash { values })
            }
        }
        d.deserialize_seq(V)
    }
}
