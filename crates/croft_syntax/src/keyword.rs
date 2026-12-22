//! Reserved words. Words such as `for`, `from` and `as` are only special in
//! one place, so they stay identifiers and the parser checks for them where
//! they're expected.

/// A reserved word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Import,
    Struct,
    Enum,
    Const,
    Constraint,
    Invariant,
    Fn,
    Let,
    Loop,
    Break,
    Spawn,
    If,
    Match,
    Native,
    Or,
    True,
    False,
}

/// Each reserved word as written, and the keyword it reads as.
const KEYWORDS: [(&str, Keyword); 17] = [
    ("import", Keyword::Import),
    ("struct", Keyword::Struct),
    ("enum", Keyword::Enum),
    ("const", Keyword::Const),
    ("constraint", Keyword::Constraint),
    ("invariant", Keyword::Invariant),
    ("fn", Keyword::Fn),
    ("let", Keyword::Let),
    ("loop", Keyword::Loop),
    ("break", Keyword::Break),
    ("spawn", Keyword::Spawn),
    ("if", Keyword::If),
    ("match", Keyword::Match),
    ("native", Keyword::Native),
    ("or", Keyword::Or),
    ("true", Keyword::True),
    ("false", Keyword::False),
];

impl Keyword {
    /// The keyword a word reads as, if it is reserved.
    pub fn from_word(word: &str) -> Option<Keyword> {
        KEYWORDS
            .iter()
            .find(|(text, _)| *text == word)
            .map(|(_, keyword)| *keyword)
    }

    /// Every reserved word.
    pub fn words() -> impl Iterator<Item = &'static str> {
        KEYWORDS.iter().map(|(text, _)| *text)
    }

    /// The keyword as written.
    pub fn as_str(self) -> &'static str {
        KEYWORDS
            .iter()
            .find(|(_, keyword)| *keyword == self)
            .map(|(text, _)| *text)
            .unwrap_or("?")
    }
}
