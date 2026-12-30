//! English obscenities of the web prior, which are never offered unless the user
//! types them. The Cyrillic lists are filtered when they are built
//! (`data/README.md`).

/// Beginnings that cover every inflection and compound.
const STEMS: &[&str] = &[
    "asshole",
    "arsehole",
    "bastard",
    "bitch",
    "blowjob",
    "bollock",
    "bullshit",
    "cocksuck",
    "cunt",
    "dickhead",
    "dildo",
    "faggot",
    "fuck",
    "jizz",
    "motherfuck",
    "nigger",
    "nigga",
    "porn",
    "pussy",
    "pussies",
    "shit",
    "slut",
    "wank",
    "whore",
];

/// Words that begin other, harmless words, so only they themselves count.
const WORDS: &[&str] = &[
    "arse", "arses", "ass", "asses", "boob", "boobs", "cock", "cocks", "cum", "cums", "dick",
    "dicks", "fag", "fags", "piss", "pissed", "pissing", "tit", "tits", "titties", "twat", "twats",
];

/// Whether the lowercase `word` is obscene.
pub fn is_profane(word: &str) -> bool {
    STEMS.iter().any(|stem| word.starts_with(stem)) || WORDS.contains(&word)
}
