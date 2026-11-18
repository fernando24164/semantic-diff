//! Partial-JSON subset assertions for fixture `facts.json`.
//!
//! The expected value is a *subset*: objects match recursively (extra keys
//! allowed), arrays match by index (the expected array may be shorter), and
//! scalars must equal. This keeps fixtures compatible with additive JSON
//! fields while still failing when the claimed behavior changes.

/// Assert `actual` contains `expected` as a subset. Panics with the JSON
/// path of the first mismatch.
pub fn assert_subset(actual: &serde_json::Value, expected: &serde_json::Value) {
    check(actual, expected, "$");
}

fn check(actual: &serde_json::Value, expected: &serde_json::Value, path: &str) {
    match expected {
        serde_json::Value::Object(map) => {
            let actual_map = actual
                .as_object()
                .unwrap_or_else(|| panic!("{path}: expected object, got {actual}"));
            for (key, want) in map {
                let got = actual_map
                    .get(key)
                    .unwrap_or_else(|| panic!("{path}: missing key '{key}' in {actual}"));
                check(got, want, &format!("{path}.{key}"));
            }
        }
        serde_json::Value::Array(want) => {
            let got = actual
                .as_array()
                .unwrap_or_else(|| panic!("{path}: expected array, got {actual}"));
            for (i, want_item) in want.iter().enumerate() {
                let got_item = got.get(i).unwrap_or_else(|| {
                    panic!(
                        "{path}: expected at least {} items, got {}",
                        i + 1,
                        got.len()
                    )
                });
                check(got_item, want_item, &format!("{path}[{i}]"));
            }
        }
        _ => {
            assert!(
                actual == expected,
                "{path}: expected {expected}, got {actual}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subset_ignores_extra_keys() {
        assert_subset(&json!({"a": 1, "b": 2}), &json!({"a": 1}));
    }

    #[test]
    fn arrays_match_by_prefix() {
        assert_subset(&json!([1, 2, 3]), &json!([1, 2]));
    }

    #[test]
    #[should_panic]
    fn mismatch_panics() {
        assert_subset(&json!({"a": 1}), &json!({"a": 2}));
    }
}
