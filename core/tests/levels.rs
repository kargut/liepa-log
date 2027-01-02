//! The level of a record: a word near its timestamp, with lines written here and with
//! `testdata/levels.log`.

mod common;

use std::fs;

use common::{Facts, logs, naive_lines, options_of, testdata};
use liepa_log_core::{LEVEL_WINDOW_BYTES, LEVEL_WORDS, Level, Store, find_level, find_timestamp};

use Level::{Debug, Error, Info, Warning};

// ------------------------------------------------------------------ the helpers

/// The timestamp of the lines that are written here. It takes 19 bytes.
const TIME: &str = "2026-03-14 09:15:02";

/// The level of a line that starts with the timestamp and goes on with `rest`.
fn after(rest: &str) -> Option<Level> {
    after_bytes(rest.as_bytes())
}

fn after_bytes(rest: &[u8]) -> Option<Level> {
    let line = [TIME.as_bytes(), rest].concat();
    find_level(&line, 0, TIME.len())
}

/// The level of a line that starts with `start`, then has the timestamp, and ends there.
fn before(start: &str) -> Option<Level> {
    around(start, "")
}

/// The level of a line with the timestamp between `start` and `rest`.
fn around(start: &str, rest: &str) -> Option<Level> {
    let line = format!("{start}{TIME}{rest}");
    find_level(line.as_bytes(), start.len(), TIME.len())
}

/// A word with a capital first letter and small letters after it.
fn capital_first(word: &str) -> String {
    let (first, rest) = word.split_at(1);
    format!("{}{rest}", first.to_uppercase())
}

/// Every word in its three spellings, with its level.
fn spellings() -> Vec<(String, Level)> {
    LEVEL_WORDS
        .iter()
        .flat_map(|&(word, level)| {
            [
                (word.to_uppercase(), level),
                (word.to_owned(), level),
                (capital_first(word), level),
            ]
        })
        .collect()
}

// -------------------------------------------------------------------- the words

#[test]
fn the_nine_words_are_the_words_of_the_table() {
    let words: Vec<(&str, Level)> = LEVEL_WORDS.to_vec();
    assert_eq!(
        words,
        [
            ("fatal", Error),
            ("critical", Error),
            ("error", Error),
            ("err", Error),
            ("warn", Warning),
            ("warning", Warning),
            ("info", Info),
            ("debug", Debug),
            ("trace", Debug),
        ]
    );
    assert_eq!(LEVEL_WINDOW_BYTES, 64);
}

#[test]
fn each_word_is_a_level_in_capitals_in_lower_case_and_with_a_capital_first_letter() {
    let spellings = spellings();
    assert_eq!(spellings.len(), 27);
    for (word, level) in &spellings {
        assert_eq!(
            after(&format!(" {word} Disk is full")),
            Some(*level),
            "{word}"
        );
        assert_eq!(before(&format!("{word} ")), Some(*level), "{word}");
    }
    // Any other mix of the two cases too.
    assert_eq!(after(" eRRoR Disk is full"), Some(Error));
    assert_eq!(after(" wArNiNg Disk is full"), Some(Warning));
    assert_eq!(before("dEBUg "), Some(Debug));
}

#[test]
fn a_word_between_these_bytes_stands_alone() {
    // What is before a word, and what is after it. Nothing at all is the start of the
    // line, the end of the line, or the timestamp right beside the word.
    let before_it = ["", " ", "[", "<", "=", ":", "\"", "|", "(", ",", "\t"];
    let after_it = ["", " ", "]", ">", "=", ":", "\"", "|", ")", ",", "\t"];
    for (word, level) in spellings() {
        for left in before_it {
            for right in after_it {
                let text = format!("{left}{word}{right}");
                assert_eq!(after(&text), Some(level), "after the time: {text:?}");
                assert_eq!(before(&text), Some(level), "before the time: {text:?}");
                // With more text around it.
                if !left.is_empty() && !right.is_empty() {
                    let text = format!(" relay{left}{word}{right}Disk is full");
                    assert_eq!(after(&text), Some(level), "{text:?}");
                }
            }
        }
    }
    // The ways of `levels.log`.
    assert_eq!(after(" proxy [WARN] Upstream is slow"), Some(Warning));
    assert_eq!(after(" billing level=DEBUG msg=\"3 lines\""), Some(Debug));
    assert_eq!(
        after(" mailer {\"level\":\"ERROR\",\"msg\":\"\"}"),
        Some(Error)
    );
    assert_eq!(after(" deploy ERROR: cannot unpack"), Some(Error));
    assert_eq!(
        after(" archiver Warning - snapshot 41 is old"),
        Some(Warning)
    );
    assert_eq!(after("\tINFO\tStarted"), Some(Info));
    assert_eq!(after(" <info> Started"), Some(Info));
    assert_eq!(after("|TRACE|Started"), Some(Debug));
    assert_eq!(after(" (FATAL) Stopped"), Some(Error));
    assert_eq!(after(",CRITICAL,Stopped"), Some(Error));
}

#[test]
fn a_word_beside_a_letter_a_digit_or_one_of_four_bytes_is_no_level() {
    for text in [
        "INFORMATION",
        "errors",
        "error_count",
        "error-handler",
        "error.log",
        "/debug/vars",
        "info2",
    ] {
        assert_eq!(after(&format!(" {text} ")), None, "{text}");
        assert_eq!(
            after(&format!(" cron Job has {text}=0 keys")),
            None,
            "{text}"
        );
        assert_eq!(before(&format!("{text} ")), None, "{text}");
    }

    // Each of them before a word, and each of them after it.
    let joining = ["_", "-", ".", "/", "a", "Z", "q", "0", "7"];
    for (word, _) in spellings() {
        for byte in joining {
            for text in [
                format!("{byte}{word}"),
                format!("{word}{byte}"),
                format!("{byte}{word}{byte}"),
            ] {
                // `WARN` and three letters can be `WARNING`, but one letter makes no word.
                assert_eq!(after(&format!(" {text} ")), None, "{text}");
                assert_eq!(after(&format!(" [{text}] ")), None, "{text}");
                assert_eq!(before(&format!("{text} ")), None, "{text}");
                assert_eq!(before(&format!("<{text}>")), None, "{text}");
            }
        }
    }
}

#[test]
fn warning_is_a_warning_err_is_an_error_and_a_word_with_a_rest_is_none() {
    assert_eq!(after(" WARNING Disk is nearly full"), Some(Warning));
    assert_eq!(after(" WARN Disk is nearly full"), Some(Warning));
    assert_eq!(after(" ERR Disk is full"), Some(Error));
    assert_eq!(after(" ERROR Disk is full"), Some(Error));
    // `WARN` does not stand alone in `WARNINGS`, and `ERR` does not in `ERRORS`: the rest
    // is letters.
    for text in [
        "WARNINGS", "WARNIN", "WARNI", "ERRORS", "ERRO", "ERRS", "ER",
    ] {
        assert_eq!(after(&format!(" {text} Disk")), None, "{text}");
    }
    // Were `ERROR` read as `ERR` with a rest, the word after it would decide.
    assert_eq!(after(" ERRORS INFO"), Some(Info));
    assert_eq!(after(" WARNINGS: 3, INFO: 7"), Some(Info));
}

#[test]
fn the_first_word_decides() {
    assert_eq!(after(" INFO retry after ERROR"), Some(Info));
    assert_eq!(after(" ERROR no INFO from the relay"), Some(Error));
    assert_eq!(after(" DEBUG WARN ERROR"), Some(Debug));
    assert_eq!(before("WARN [ERROR] "), Some(Warning));
    // A word that is no level is passed over.
    assert_eq!(
        after(" [error-handler] INFO Handler registered"),
        Some(Info)
    );
    assert_eq!(after(" errors=3 level=warn"), Some(Warning));
}

#[test]
fn a_word_before_the_timestamp_wins_over_a_word_after_it() {
    let line = "ERROR 2026-03-14 09:15:02 INFO text";
    assert_eq!(find_level(line.as_bytes(), 6, TIME.len()), Some(Error));
    assert_eq!(around("ERROR ", " INFO text"), Some(Error));
    assert_eq!(around("[debug] ", " FATAL text"), Some(Debug));
    // Without a word before it, the word after it decides.
    assert_eq!(around("[main] ", " INFO text"), Some(Info));
    assert_eq!(around("error_count=1 ", " INFO text"), Some(Info));
    // A timestamp at byte 0 has no window before it.
    assert_eq!(around("", " INFO text"), Some(Info));
    // A word is not looked for inside the timestamp: an epoch has none, and this line has
    // a word where a caller says the timestamp is.
    assert_eq!(find_level(b"ERROR INFO", 0, 5), Some(Info));
    assert_eq!(find_level(b"ERROR INFO", 0, 10), None);
    assert_eq!(find_level(b"ERROR INFO", 6, 4), Some(Error));
}

#[test]
fn a_window_is_64_bytes_and_a_word_must_be_inside_it() {
    for (word, level) in spellings() {
        // After the timestamp: the word ends at byte 64, and one byte further.
        let fill = " ".repeat(64 - word.len());
        assert_eq!(after(&format!("{fill}{word}")), Some(level), "{word}");
        assert_eq!(after(&format!("{fill}{word} Disk")), Some(level), "{word}");
        assert_eq!(after(&format!("{fill} {word}")), None, "{word}");
        assert_eq!(after(&format!("{fill} {word} Disk")), None, "{word}");

        // Before the timestamp: the word starts 64 bytes before it, and one byte further.
        assert_eq!(before(&format!("{word}{fill}")), Some(level), "{word}");
        assert_eq!(before(&format!("x {word}{fill}")), Some(level), "{word}");
        assert_eq!(before(&format!("{word}{fill} ")), None, "{word}");
        assert_eq!(before(&format!("x {word}{fill} ")), None, "{word}");
    }

    // A window that holds a part of a word holds no word, whatever the part is.
    let fill = " ".repeat(60);
    assert_eq!(after(&format!("{fill}INFO")), Some(Info));
    assert_eq!(after(&format!("{fill} INFO")), None);
    assert_eq!(after(&format!("{fill}  CRITICAL")), None);
    assert_eq!(before(&format!("CRITICAL{}", " ".repeat(57))), None);

    // The two ends of a window count as standing alone, also where the line goes on with
    // a letter: nothing outside the window is looked at.
    assert_eq!(after(&format!("{fill}INFOrmation")), Some(Info));
    assert_eq!(before(&format!("my{}{fill}", "INFO")), Some(Info));

    // A word past the window does not keep a later window from being read.
    let far = format!("ERROR{} ", " ".repeat(64));
    assert_eq!(around(&far, " WARN text"), Some(Warning));
}

#[test]
fn a_line_that_ends_with_the_timestamp_and_a_long_line_without_a_level() {
    assert_eq!(after(""), None);
    assert_eq!(before(""), None);
    assert_eq!(before("relay "), None);
    assert_eq!(before("relay WARN "), Some(Warning));
    assert_eq!(find_level(b"", 0, 0), None);

    // A megabyte of text after the timestamp, and a megabyte before it.
    let long = "lines of the relay ".repeat(56_000);
    assert!(long.len() > 1_000_000);
    assert_eq!(after(&format!(" {long}")), None);
    assert_eq!(before(&long), None);
    assert_eq!(around(&long, &long), None);
    // A level in it that is far from the timestamp is none.
    assert_eq!(after(&format!(" {long}ERROR {long}")), None);
    assert_eq!(after(&format!(" WARN {long}")), Some(Warning));

    // A caller that names a place outside the line gets no level, and no panic.
    assert_eq!(find_level(b"INFO text", 100, 19), Some(Info));
    assert_eq!(find_level(b"text", 100, 19), None);
    assert_eq!(find_level(b"INFO text", 0, usize::MAX), None);
    assert_eq!(find_level(b"INFO text", usize::MAX, usize::MAX), Some(Info));
}

#[test]
fn bytes_that_are_not_utf_8_around_a_word_do_not_stop_it() {
    assert_eq!(after_bytes(b" \xFFERROR\xFE Disk is full"), Some(Error));
    assert_eq!(after_bytes(b"\xC3WARN\xA9"), Some(Warning));
    assert_eq!(after_bytes(b" \xFF\xFF\xFF info \xC4"), Some(Info));
    assert_eq!(after_bytes(b" \x80\x81 relay \x00DEBUG\x00"), Some(Debug));
    let line = b"\xF0\x9F\x98FATAL\xFF 2026-03-14 09:15:02 text";
    assert_eq!(find_level(line, 10, TIME.len()), Some(Error));
    // Only ASCII letters are letters: a letter of two bytes beside a word does not join
    // it, and is not folded into one.
    assert_eq!(after(" éERRORé "), Some(Error));
    assert_eq!(after(" ÉRROR "), None);
    assert_eq!(after(" INFOⓘ "), Some(Info));
    // The long s is not an `s`.
    assert_eq!(after(" DEBUGſ "), Some(Debug));
}

// -------------------------------------------------------------------- levels.log

/// The level of every record of a log of `testdata/`, by the number of its first line.
fn levels_of(name: &str, facts: &Facts) -> Vec<(u64, Option<Level>)> {
    let index = Store::new()
        .index(&testdata(name), &options_of(facts), || false)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let format = index.detection.format.expect("a log with a family");
    let data = fs::read(testdata(name)).unwrap();
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&data);
    (1..)
        .zip(naive_lines(data))
        .filter_map(|(number, (_, bytes))| {
            let (at, timestamp) = find_timestamp(format, bytes)?;
            Some((number, find_level(bytes, at, timestamp.len)))
        })
        .collect()
}

/// How many of the levels are each of the five: errors, warnings, info, debug and none.
fn counts(levels: &[(u64, Option<Level>)]) -> [u64; 5] {
    let mut counts = [0; 5];
    for (_, level) in levels {
        let place = match level {
            Some(Error) => 0,
            Some(Warning) => 1,
            Some(Info) => 2,
            Some(Debug) => 3,
            None => 4,
        };
        counts[place] += 1;
    }
    counts
}

/// The five level keys of the facts of a log.
fn level_keys(facts: &Facts) -> [u64; 5] {
    [
        "level_errors",
        "level_warnings",
        "level_info",
        "level_debug",
        "level_none",
    ]
    .map(|key| facts.number(key))
}

#[test]
fn every_line_of_levels_log_has_the_level_that_its_facts_give() {
    let facts = Facts::of("levels.log");
    let levels = levels_of("levels.log", &facts);
    assert_eq!(levels.len() as u64, facts.number("records"));

    // Every line, as a reader of the file sees it.
    let expected = [
        Some(Info),    // 1: INFO
        Some(Debug),   // 2: DEBUG
        Some(Info),    // 3: [main] INFO
        Some(Debug),   // 4: [main] TRACE
        Some(Info),    // 5: level=INFO
        None,          // 6: no word
        Some(Info),    // 7: info
        Some(Info),    // 8: INFO, and `error` later in the message
        Some(Info),    // 9: [error-handler] INFO
        None,          // 10: error_count=0
        Some(Warning), // 11: WARNING
        Some(Warning), // 12: Warning -
        Some(Debug),   // 13: level=DEBUG
        None,          // 14: /var/demo/log/error.log
        None,          // 15: errors
        Some(Warning), // 16: [WARN]
        Some(Warning), // 17: WARN
        Some(Error),   // 18: "level":"ERROR"
        Some(Error),   // 19: CRITICAL
        Some(Error),   // 20: ERR
        Some(Error),   // 21: ERROR
        Some(Error),   // 22: FATAL
        Some(Error),   // 23: ERROR:
        None,          // 24: no word
        None,          // 25: no word
        None,          // 26: GET /debug/vars
        Some(Info),    // 27: INFO
        Some(Info),    // 28: INFO
        None,          // 29: ERROR, 66 bytes after the timestamp
        Some(Info),    // 30: INFO
    ];
    let expected: Vec<(u64, Option<Level>)> = (1..).zip(expected).collect();
    assert_eq!(levels, expected);
    assert_eq!(counts(&levels), level_keys(&facts));

    // The seven traps: the first two are info, and the other five have no level.
    let traps = facts.numbers("trap_lines");
    assert_eq!(traps.len(), 7);
    let level_of = |line: u64| levels[line as usize - 1].1;
    for (place, &line) in traps.iter().enumerate() {
        let expected = if place < 2 { Some(Info) } else { None };
        assert_eq!(level_of(line), expected, "line {line}");
    }
    // The last one has its word too far from the timestamp: it starts 66 bytes after it,
    // and a word must end within 64.
    let far = facts.number("far_word_line");
    assert_eq!(traps.last(), Some(&far));
    let data = fs::read_to_string(testdata("levels.log")).unwrap();
    let line = data.lines().nth(far as usize - 1).unwrap();
    assert_eq!(line.find("ERROR"), Some(23 + 66));
    assert!(line.ends_with("ERROR"));
    assert_eq!(find_level(line.as_bytes(), 0, 23), None);
    // With six bytes fewer before it, the word ends at byte 65. With seven, it is a level.
    let nearer = |bytes: usize| format!("{}{}", &line[..24], &line[24 + bytes..]);
    assert_eq!(find_level(nearer(6).as_bytes(), 0, 23), None);
    assert_eq!(find_level(nearer(7).as_bytes(), 0, 23), Some(Error));
}

#[test]
fn every_log_with_level_keys_has_the_levels_of_its_facts() {
    let mut with_keys = 0;
    for (name, facts) in logs() {
        if facts.get("level_errors").is_none() {
            continue;
        }
        with_keys += 1;
        let levels = levels_of(&name, &facts);
        assert_eq!(levels.len() as u64, facts.number("records"), "{name}");
        assert_eq!(counts(&levels), level_keys(&facts), "{name}");
        // The keys add up to the records.
        assert_eq!(
            level_keys(&facts).iter().sum::<u64>(),
            facts.number("records"),
            "{name}"
        );
    }
    // The five easy logs, and the three of step 3.
    assert_eq!(with_keys, 8);
}
