use super::json::{to_raw, JsonVal};

pub fn encode(value: &JsonVal) -> String {
    toon_format::encode_default(&to_raw(value))
        .unwrap_or_else(|e| format!("error: output encoding failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::super::json::{arb_canonical_json, obj, to_minified_string, JsonVal};
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject(value: &JsonVal) -> String {
        encode(value)
    }

    #[test]
    fn encodes_ordered_object_to_toon() {
        let doc = obj([
            ("id", JsonVal::from("a1")),
            ("bytes", JsonVal::from(512_u64)),
        ]);
        let out = subject(&doc);
        assert_eq!(out, "id: a1\nbytes: 512");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn encodes_any_canonical_json_deterministically_without_failure(
            val in arb_canonical_json()
        ) {
            let first = subject(&val);
            let second = subject(&val);
            prop_assert_eq!(&first, &second);
            prop_assert!(!first.starts_with("error: output encoding failed:"));
        }

        #[test]
        fn uniform_row_tables_encode_more_compactly_than_minified_json(
            rows in collection::vec(
                ("[a-z]{8}", 1u64..1_000_000, "/[a-z]{2,8}/[a-z]{2,8}"),
                5..25
            )
        ) {
            let items: Vec<JsonVal> = rows
                .iter()
                .map(|(id, size, path)| {
                    obj([
                        ("id", JsonVal::from(id.as_str())),
                        ("size", JsonVal::from(*size)),
                        ("path", JsonVal::from(path.as_str())),
                    ])
                })
                .collect();
            let doc = obj([("items", JsonVal::Arr(items))]);
            let toon_out = subject(&doc);
            let json_out = to_minified_string(&doc);
            let is_json = toon_out.trim_start().starts_with('{');
            let expected_header = format!("items[{}]{{id,size,path}}:", rows.len());
            prop_assert!(!is_json);
            prop_assert!(toon_out.contains(&expected_header), "{toon_out}");
            prop_assert!(toon_out.len() < json_out.len());
        }
    }
}
