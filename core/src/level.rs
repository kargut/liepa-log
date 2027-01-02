//! The level of a record: a word near its timestamp.
//!
//! Nine words are levels, in any letter case, and each counts as one of four levels. A word
//! is looked for in two windows of the first line of a record: the bytes before the
//! timestamp, then the bytes after it. It counts only when it stands alone.
//!
//! This is asked for every record of a file, so nothing is allocated, no line is copied and
//! no byte is read twice.

/// The level of a record, as the timeline counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// `FATAL`, `CRITICAL`, `ERROR` or `ERR`.
    Error = 1,
    /// `WARN` or `WARNING`.
    Warning = 2,
    /// `INFO`.
    Info = 3,
    /// `DEBUG` or `TRACE`.
    Debug = 4,
}

/// How many bytes before the timestamp, and how many after it, are looked at for a level.
pub const LEVEL_WINDOW_BYTES: usize = 64;

/// The words that are levels, in lower case, with the level that each counts as.
pub const LEVEL_WORDS: [(&str, Level); 9] = [
    ("fatal", Level::Error),
    ("critical", Level::Error),
    ("error", Level::Error),
    ("err", Level::Error),
    ("warn", Level::Warning),
    ("warning", Level::Warning),
    ("info", Level::Info),
    ("debug", Level::Debug),
    ("trace", Level::Debug),
];

/// The longest of the words, in bytes.
const LONGEST_WORD: usize = 8;

/// The bytes that a word does not stand alone beside: the ASCII letters and digits, and
/// `_`, `-`, `.` and `/`. A run of such bytes is one piece of text, and a level is a piece
/// that is one of the words and nothing more.
const JOINS: [bool; 256] = {
    let mut joins = [false; 256];
    let mut byte = 0;
    while byte < 256 {
        joins[byte] =
            (byte as u8).is_ascii_alphanumeric() || matches!(byte as u8, b'_' | b'-' | b'.' | b'/');
        byte += 1;
    }
    joins
};

/// The bit that a small ASCII letter has and its capital letter has not, in each of eight
/// bytes.
const SMALL: u64 = 0x2020_2020_2020_2020;
/// The highest bit of each of eight bytes.
const HIGH: u64 = 0x8080_8080_8080_8080;

/// Up to eight bytes in one number, the first byte lowest, each with the bit set that makes
/// a capital letter a small one.
///
/// Only a letter becomes a small letter by that bit. So the number of a word is the number
/// of that word in any letter case, and of no other bytes.
const fn key(bytes: &[u8]) -> u64 {
    let mut key = 0;
    let mut at = 0;
    while at < bytes.len() {
        key |= ((bytes[at] | 0x20) as u64) << (8 * at);
        at += 1;
    }
    key
}

/// The numbers whose first bytes are kept, for zero to eight bytes.
const FIRST_BYTES: [u64; 9] = {
    let mut masks = [0; 9];
    let mut len = 1;
    while len < 9 {
        masks[len] = u64::MAX >> (64 - 8 * len);
        len += 1;
    }
    masks
};

/// A number that puts the numbers of the nine words at nine different places of sixteen,
/// when the product is cut to its four highest bits. It was found by trying. With a number
/// that puts two words at one place, the build fails.
const SPREAD: u64 = 0x1027_C4D1_C386_BBC5;

/// The place of the number of a piece among the sixteen.
#[inline]
const fn place(key: u64) -> usize {
    (key.wrapping_mul(SPREAD) >> 60) as usize
}

/// The nine words at their places: the number of each word, and its level. A place without
/// a word has the number 0, which is the number of no piece that has a byte.
const PLACES: [(u64, Option<Level>); 16] = {
    let mut places = [(0, None); 16];
    let mut word = 0;
    while word < LEVEL_WORDS.len() {
        let (text, level) = LEVEL_WORDS[word];
        let key = key(text.as_bytes());
        assert!(places[place(key)].1.is_none(), "two words at one place");
        places[place(key)] = (key, Some(level));
        word += 1;
    }
    places
};

/// The level of a run of letters with this number, or nothing when it is none of the
/// words. Which word it is decides no branch: the words of a file differ from record to
/// record, and a processor cannot guess them.
#[inline]
fn level_of_key(key: u64) -> Option<Level> {
    let (word, level) = PLACES[place(key)];
    if word == key { level } else { None }
}

/// The level of a piece of text, or nothing when it is none of the words. A piece is a run
/// of bytes that join, with a byte that does not join, or an end of the window, on each
/// side.
#[inline]
fn level_of_piece(piece: &[u8]) -> Option<Level> {
    if piece.len() > LONGEST_WORD {
        return None;
    }
    // A piece with a byte that is no letter has the number of no word.
    level_of_key(key(piece))
}

/// How many of eight bytes are ASCII letters, counted from the first byte on and up to the
/// first byte that is none. Each byte has the bit of the small letters set.
#[inline]
fn letters_at_the_start(small: u64) -> usize {
    // For a byte under 128, the highest bit of the sum says whether it is `a` or more, and
    // whether it is more than `z`. No sum is over 255, so no byte changes its neighbour.
    let low = small & !HIGH;
    let from_a = low + 0x1F1F_1F1F_1F1F_1F1F;
    let past_z = low + 0x0505_0505_0505_0505;
    let letters = from_a & !past_z & !small & HIGH;
    // The first byte whose bit is clear. With all eight set, there are 64 zeros.
    ((letters ^ HIGH).trailing_zeros() / 8) as usize
}

/// The level of the piece of text that starts at the first of nine bytes, or nothing when
/// that piece is none of the words. The nine bytes are the longest word and the byte after
/// it.
///
/// The piece is a word when the letters it starts with are a word, and the byte after
/// those letters does not join.
#[inline]
fn level_of_nine(nine: &[u8; 9]) -> Option<Level> {
    let [eight @ .., _] = nine;
    let small = u64::from_le_bytes(*eight) | SMALL;
    let letters = letters_at_the_start(small);
    let level = level_of_key(small & FIRST_BYTES[letters]);
    if JOINS[nine[letters] as usize] {
        None
    } else {
        level
    }
}

/// The level of the first word in a window that is a level, or nothing.
///
/// The two ends of the window count as standing alone. A word that the window holds only a
/// part of is not looked for outside it.
#[inline]
fn level_in(window: &[u8]) -> Option<Level> {
    let mut at = 0;
    while at < window.len() {
        if !JOINS[window[at] as usize] {
            at += 1;
            continue;
        }
        // A piece of text starts here: the byte before it does not join, or the window
        // starts.
        let start = at;
        let nine = window[start..].first_chunk::<9>();
        if let Some(nine) = nine
            && let Some(level) = level_of_nine(nine)
        {
            return Some(level);
        }
        at += 1;
        while at < window.len() && JOINS[window[at] as usize] {
            at += 1;
        }
        // In the last bytes of a window, a piece can end with the window.
        if nine.is_none()
            && let Some(level) = level_of_piece(&window[start..at])
        {
            return Some(level);
        }
    }
    None
}

/// Finds the level of a record.
///
/// `line` holds the bytes of the first line of the record, `timestamp_at` is the byte where
/// its timestamp starts, and `timestamp_len` is how many bytes the timestamp takes. They
/// are what a walk hands to a collector, and no line is read again.
///
/// - **The words** are those of [`LEVEL_WORDS`], in any letter case. Only ASCII letters are
///   folded.
/// - **A word counts when it stands alone:** the byte before it and the byte after it is
///   not an ASCII letter, not a digit, and none of `_`, `-`, `.` and `/`. The start and the
///   end of a window count as standing alone.
/// - **Two windows** are looked at. When the timestamp does not start at byte 0: the
///   [`LEVEL_WINDOW_BYTES`] bytes before it, or all bytes before it when there are fewer.
///   Then the [`LEVEL_WINDOW_BYTES`] bytes after its last byte, or what the line has.
/// - **The first window that holds a word decides,** and in a window the word that starts
///   first.
///
/// Nothing is allocated, and each byte of the two windows is looked at once at most.
#[inline]
pub fn find_level(line: &[u8], timestamp_at: usize, timestamp_len: usize) -> Option<Level> {
    let start = timestamp_at.min(line.len());
    if start > 0 {
        let before = &line[start.saturating_sub(LEVEL_WINDOW_BYTES)..start];
        if let Some(level) = level_in(before) {
            return Some(level);
        }
    }
    let end = start.saturating_add(timestamp_len).min(line.len());
    let after = &line[end..line.len().min(end.saturating_add(LEVEL_WINDOW_BYTES))];
    level_in(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The level of a piece by both ways to find it: alone, and as the start of nine
    /// bytes that go on with each byte that does not join.
    fn both(piece: &[u8]) -> Option<Level> {
        let alone = level_of_piece(piece);
        for after in [b' ', b']', b'=', b':', b'"', 0, 0xFF] {
            let mut nine = [after; 9];
            nine[..piece.len()].copy_from_slice(piece);
            assert_eq!(level_of_nine(&nine), alone, "{piece:?} and {after}");
        }
        alone
    }

    #[test]
    fn every_word_is_a_level_and_as_long_as_a_piece_can_be() {
        for (word, level) in LEVEL_WORDS {
            assert!((1..=LONGEST_WORD).contains(&word.len()), "{word}");
            assert_eq!(both(word.as_bytes()), Some(level), "{word}");
            assert_eq!(both(word.to_uppercase().as_bytes()), Some(level), "{word}");
        }
        assert_eq!(LEVEL_WORDS.len(), 9);
        // Seven places of the sixteen have no word.
        assert_eq!(PLACES.iter().filter(|place| place.1.is_none()).count(), 7);
        assert_eq!(level_of_piece(b""), None);
        assert_eq!(level_of_piece(b"criticals"), None);
    }

    #[test]
    fn a_byte_that_the_bit_of_the_small_letters_changes_is_no_letter_of_a_word() {
        // `_` has that bit clear, as a capital letter has, and becomes no letter by it.
        assert_eq!(both(b"in_o"), None);
        assert_eq!(both(b"_rr"), None);
        // A digit, and the three other bytes that join, have it set.
        assert_eq!(both(b"err0r"), None);
        assert_eq!(both(b"war-"), None);
        // The bytes beside the letters, and bytes that differ from a letter in another
        // bit.
        for piece in [
            &b"@rr"[..],
            b"`rr",
            b"%rr",
            b"[arn",
            b"{arn",
            b"\x05rr",
            b"er\x12",
        ] {
            assert_eq!(level_of_piece(piece), None, "{piece:?}");
            let mut nine = [b' '; 9];
            nine[..piece.len()].copy_from_slice(piece);
            assert_eq!(level_of_nine(&nine), None, "{piece:?}");
        }
    }

    #[test]
    fn the_letters_at_the_start_of_eight_bytes_are_counted() {
        let count = |bytes: &[u8; 8]| letters_at_the_start(u64::from_le_bytes(*bytes) | SMALL);
        assert_eq!(count(b"INFO  [m"), 4);
        assert_eq!(count(b"warning:"), 7);
        assert_eq!(count(b"critical"), 8);
        assert_eq!(count(b" info   "), 0);
        assert_eq!(count(b"e rror  "), 1);
        assert_eq!(count(b"az AZ   "), 2);
        assert_eq!(count(b"AZaz0   "), 4);
        // Every byte, at every place: a letter is counted and no other byte is.
        for byte in 0..=255u8 {
            for at in 0..8 {
                let mut bytes = *b"abcdwxyz";
                bytes[at] = byte;
                let expected = if byte.is_ascii_alphabetic() { 8 } else { at };
                assert_eq!(count(&bytes), expected, "{byte} at {at}");
            }
        }
    }

    #[test]
    fn a_piece_that_goes_on_after_a_word_is_no_level() {
        for (word, _) in LEVEL_WORDS {
            for after in *b"aZ0_-./" {
                let mut nine = [b' '; 9];
                nine[..word.len()].copy_from_slice(word.as_bytes());
                nine[word.len()] = after;
                assert_eq!(level_of_nine(&nine), None, "{word} and {after}");
            }
        }
        // `WARN` goes on to `WARNING`, and `ERR` to `ERROR`: each is the longer word.
        assert_eq!(level_of_nine(b"warning  "), Some(Level::Warning));
        assert_eq!(level_of_nine(b"warnings "), None);
        assert_eq!(level_of_nine(b"error    "), Some(Level::Error));
        assert_eq!(level_of_nine(b"errors   "), None);
        assert_eq!(level_of_nine(b"critical "), Some(Level::Error));
        assert_eq!(level_of_nine(b"criticals"), None);
    }

    #[test]
    fn a_word_at_the_end_of_a_window_is_found_without_the_nine_bytes() {
        // Fewer than nine bytes from the start of the word to the end of the window.
        for (word, level) in LEVEL_WORDS {
            for before in ["", " ", "a ", "relay [", "one two three four "] {
                for after in ["", " ", "]", "] x", "=1 and 2"] {
                    let window = format!("{before}{word}{after}");
                    assert_eq!(level_in(window.as_bytes()), Some(level), "{window:?}");
                }
            }
        }
        assert_eq!(level_in(b"warnin"), None);
        assert_eq!(level_in(b"errors"), None);
        assert_eq!(level_in(b""), None);
    }

    #[test]
    fn only_the_sixty_six_bytes_join() {
        let joining = JOINS.iter().filter(|&&joins| joins).count();
        assert_eq!(joining, 26 + 26 + 10 + 4);
        assert!(JOINS[b'_' as usize] && JOINS[b'/' as usize]);
        assert!(!JOINS[b' ' as usize] && !JOINS[b':' as usize] && !JOINS[0xC3]);
    }
}
