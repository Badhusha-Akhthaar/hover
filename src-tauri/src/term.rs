//! Checks that a selection is a word or a short phrase.

pub const MAX_CHARS: usize = 60;
pub const MAX_WORDS: usize = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum TermError {
    Empty,
    TooLong,
    NotAWord,
}

impl TermError {
    pub fn message(&self) -> String {
        match self {
            Self::Empty => "Nothing is selected. Select a word, then press the shortcut.".into(),
            Self::TooLong => format!(
                "That selection is too long. Select a word or a short phrase \
                 (up to {MAX_WORDS} words and {MAX_CHARS} characters)."
            ),
            Self::NotAWord => "That selection has no word in it.".into(),
        }
    }
}

/// Trims the selection, joins its whitespace and checks its length.
pub fn parse(selection: &str) -> Result<String, TermError> {
    let mut words = selection.split_whitespace();
    // One more than the limit is enough to know that it is too long.
    let taken: Vec<&str> = words.by_ref().take(MAX_WORDS + 1).collect();
    if taken.is_empty() {
        return Err(TermError::Empty);
    }
    let term = taken.join(" ");
    if taken.len() > MAX_WORDS || term.chars().count() > MAX_CHARS {
        return Err(TermError::TooLong);
    }
    if !term.chars().any(char::is_alphabetic) {
        return Err(TermError::NotAWord);
    }
    Ok(term)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_and_joins_whitespace() {
        assert_eq!(parse("  serendipity\r\n").unwrap(), "serendipity");
        assert_eq!(parse("in \t the\nmeantime").unwrap(), "in the meantime");
    }

    #[test]
    fn accepts_other_scripts() {
        assert_eq!(parse("சொல்").unwrap(), "சொல்");
        assert_eq!(parse("言葉").unwrap(), "言葉");
    }

    #[test]
    fn enforces_both_limits() {
        assert!(parse("one two three four five").is_ok());
        assert_eq!(
            parse("one two three four five six"),
            Err(TermError::TooLong)
        );
        assert!(parse(&"é".repeat(MAX_CHARS)).is_ok());
        assert_eq!(parse(&"é".repeat(MAX_CHARS + 1)), Err(TermError::TooLong));
    }

    #[test]
    fn rejects_blank_and_wordless_text() {
        assert_eq!(parse(" \n\t"), Err(TermError::Empty));
        assert_eq!(parse("123 --- 45"), Err(TermError::NotAWord));
    }
}
