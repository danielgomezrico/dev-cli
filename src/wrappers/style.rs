use colored::Colorize;

pub fn green(text: &str) -> String {
    text.green().to_string()
}

pub fn red(text: &str) -> String {
    text.red().to_string()
}

pub fn yellow(text: &str) -> String {
    text.yellow().to_string()
}

pub fn cyan(text: &str) -> String {
    text.cyan().to_string()
}

pub fn dimmed(text: &str) -> String {
    text.dimmed().to_string()
}

pub fn bold(text: &str) -> String {
    text.bold().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_helpers_preserve_message_content() {
        assert!(green("ok").contains("ok"));
        assert!(red("fail").contains("fail"));
        assert!(yellow("warn").contains("warn"));
        assert!(cyan("info").contains("info"));
        assert!(dimmed("note").contains("note"));
        assert!(bold("head").contains("head"));
    }
}
