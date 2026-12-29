use super::json::{to_raw, JsonVal};

pub fn encode(value: &JsonVal) -> String {
    toon_format::encode_default(&to_raw(value))
        .unwrap_or_else(|e| format!("error: output encoding failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::super::json::{obj, JsonVal};
    use super::*;

    #[test]
    fn encodes_ordered_object_to_toon() {
        let doc = obj([
            ("id", JsonVal::from("a1")),
            ("bytes", JsonVal::from(512_u64)),
        ]);
        let out = encode(&doc);
        assert_eq!(out, "id: a1\nbytes: 512");
    }
}
