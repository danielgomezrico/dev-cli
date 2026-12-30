use colored::Colorize;

pub fn green(text: &str) -> String {
    text.green().to_string()
}

pub fn green_bold(text: &str) -> String {
    text.green().bold().to_string()
}

pub fn red(text: &str) -> String {
    text.red().to_string()
}

pub fn red_bold(text: &str) -> String {
    text.red().bold().to_string()
}

pub fn yellow(text: &str) -> String {
    text.yellow().to_string()
}

pub fn cyan(text: &str) -> String {
    text.cyan().to_string()
}

pub fn cyan_bold(text: &str) -> String {
    text.cyan().bold().to_string()
}

pub fn dimmed(text: &str) -> String {
    text.dimmed().to_string()
}

pub fn bold(text: &str) -> String {
    text.bold().to_string()
}

#[cfg(test)]
pub fn set_color_override(enabled: bool) {
    colored::control::set_override(enabled);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn strip_ansi(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\x1b' && chars.peek() == Some(&'[') {
                let _ = chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    #[test]
    fn style_helpers_preserve_message_content() {
        assert!(green("ok").contains("ok"));
        assert!(green_bold("ok").contains("ok"));
        assert!(red("fail").contains("fail"));
        assert!(red_bold("fail").contains("fail"));
        assert!(yellow("warn").contains("warn"));
        assert!(cyan("info").contains("info"));
        assert!(cyan_bold("info").contains("info"));
        assert!(dimmed("note").contains("note"));
        assert!(bold("head").contains("head"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn every_style_wrapper_preserves_visible_text_verbatim(
            text in "[A-Za-z0-9 _./:✓✗↳-]{0,48}"
        ) {
            for styled in [
                green(&text),
                green_bold(&text),
                red(&text),
                red_bold(&text),
                yellow(&text),
                cyan(&text),
                cyan_bold(&text),
                dimmed(&text),
                bold(&text),
            ] {
                prop_assert!(styled.contains(&text));
                prop_assert_eq!(strip_ansi(&styled), text.as_str());
            }
        }
    }
}
