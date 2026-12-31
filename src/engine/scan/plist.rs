pub fn after_key<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("<key>{key}</key>");
    let at = xml.find(&marker)? + marker.len();
    Some(xml[at..].trim_start())
}

pub fn is_true(xml: &str, key: &str) -> bool {
    after_key(xml, key).is_some_and(|rest| rest.starts_with("<true/>"))
}

pub fn value(xml: &str, key: &str, tag: &str) -> Option<String> {
    let rest = after_key(xml, key)?.strip_prefix(&format!("<{tag}>"))?;
    let end = rest.find(&format!("</{tag}>"))?;
    Some(
        rest[..end]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject(name: &str, flag: bool) -> String {
        let escaped = name
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            "<dict><key>flag</key><{flag}/><key>name</key>\n\t<string>{escaped}</string></dict>"
        )
    }

    proptest! {
        #[test]
        fn escaped_values_and_flags_round_trip(name in "[a-z&<> ;]{0,24}", flag in any::<bool>()) {
            let xml = subject(&name, flag);
            prop_assert_eq!(value(&xml, "name", "string"), Some(name));
            prop_assert_eq!(is_true(&xml, "flag"), flag);
            prop_assert_eq!(value(&xml, "missing", "string"), None);
        }
    }
}
