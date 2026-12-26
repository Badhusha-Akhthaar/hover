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

/// Trims the selection and the punctuation around it, joins its whitespace and checks its length.
pub fn parse(selection: &str) -> Result<String, TermError> {
    let mut words = selection.split_whitespace();
    // One more than the limit is enough to know that it is too long.
    let taken: Vec<&str> = words.by_ref().take(MAX_WORDS + 1).collect();
    if taken.is_empty() {
        return Err(TermError::Empty);
    }
    let joined = taken.join(" ");
    let around = |c: char| !c.is_alphanumeric() && !is_mark(c);
    let term = joined.trim_matches(around).to_string();
    if taken.len() > MAX_WORDS || term.chars().count() > MAX_CHARS {
        return Err(TermError::TooLong);
    }
    if !term.chars().any(char::is_alphabetic) {
        return Err(TermError::NotAWord);
    }
    Ok(term)
}

/// Whether `c` belongs to the letter before it, as vowel signs do in Tamil, Hindi and others.
/// They are not alphanumeric to Rust in every case, so only known punctuation is trimmed.
fn is_mark(c: char) -> bool {
    !c.is_ascii()
        && !matches!(c, '\u{2010}'..='\u{205E}' | '\u{3000}'..='\u{303F}' | '«' | '»' | '¿' | '¡')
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
    fn trims_punctuation_around_but_not_inside() {
        assert_eq!(parse("“Serendipity,”").unwrap(), "Serendipity");
        assert_eq!(parse("(well-being).").unwrap(), "well-being");
        assert_eq!(parse("don’t!").unwrap(), "don’t");
        assert_eq!(parse("நன்றி.").unwrap(), "நன்றி");
        assert_eq!(parse("कि").unwrap(), "कि");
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
