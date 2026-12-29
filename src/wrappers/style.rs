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
}
