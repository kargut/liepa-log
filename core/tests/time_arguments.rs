//! Time arguments: a time as a caller writes it becomes a time of the file.
//!
//! Each test asks the store for the index of a file, and then reads times against it. A
//! time is compared by writing it back as ISO text.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{Facts, logs};
use liepa_log_core::{AskedTime, Index, IndexOptions, Store, TimeFormat, Zone, parse_time};

// ------------------------------------------------------------------ the helpers

const NO_OPTIONS: IndexOptions = IndexOptions {
    time_format: None,
    year: None,
};

/// The options that name the year of the last record.
fn year(year: i32) -> IndexOptions {
    IndexOptions {
        time_format: None,
        year: Some(year),
    }
}

/// The options that name the time format.
fn time_format(text: &str) -> IndexOptions {
    IndexOptions {
        time_format: Some(text.parse::<TimeFormat>().unwrap()),
        year: None,
    }
}

/// A file that times are asked of: its path as the caller wrote it, and its index.
struct Asked {
    path: PathBuf,
    index: Arc<Index>,
}

impl Asked {
    /// A file at a path, with its index from a new store.
    fn file(path: PathBuf, options: &IndexOptions) -> Asked {
        let index = Store::new()
            .index(&path, options, || false)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        Asked { path, index }
    }

    /// A file of `testdata/` with options. The tests run in the folder of the crate, one
    /// folder below it, and the path is written with `/` so that a message is the same
    /// text on every system.
    fn log_with(name: &str, options: &IndexOptions) -> Asked {
        Asked::file(PathBuf::from(format!("../testdata/{name}")), options)
    }

    /// A file of `testdata/`.
    fn log(name: &str) -> Asked {
        Asked::log_with(name, &NO_OPTIONS)
    }

    /// A file that a test made. Every test names its own files.
    fn made(name: &str, data: &str, options: &IndexOptions) -> Asked {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("time_arguments");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        fs::write(&path, data).unwrap();
        Asked::file(path, options)
    }

    fn read(&self, text: &str) -> Result<AskedTime, liepa_log_core::Error> {
        parse_time(text, &self.path, &self.index)
    }

    /// The text read as a time.
    fn time(&self, text: &str) -> AskedTime {
        self.read(text)
            .unwrap_or_else(|error| panic!("{}: {error}", self.path.display()))
    }

    /// The text read as a time, and written back as all times of the file are.
    fn iso(&self, text: &str) -> String {
        self.time(text).time.to_iso(self.index.zoned())
    }

    /// The zone of the file that was filled in for the text, or nothing.
    fn filled(&self, text: &str) -> Option<Zone> {
        self.time(text).filled_zone
    }

    /// The message of a text that is refused.
    fn message(&self, text: &str) -> String {
        match self.read(text) {
            Ok(asked) => panic!(
                "{text:?} was read as {}",
                asked.time.to_iso(self.index.zoned())
            ),
            Err(error) => error.to_string(),
        }
    }
}

/// The message of a text that is none of the four forms.
fn not_a_time(text: &str) -> String {
    format!(
        "{text:?} is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
         2026-03-14 11:52, 2026-03-14 or 11:52"
    )
}

/// The options that the facts of a log ask for: a syslog file does not say its year.
fn options_of(facts: &Facts) -> IndexOptions {
    IndexOptions {
        time_format: None,
        year: facts
            .get("year_of_last_record")
            .map(|_| facts.number("year_of_last_record") as i32),
    }
}

/// Every log of `testdata/` that has a family, with its facts.
fn logs_with_a_family() -> Vec<(String, Facts, Asked)> {
    let logs: Vec<(String, Facts, Asked)> = logs()
        .into_iter()
        .filter(|(_, facts)| facts.get("refused").is_none() && facts.text("family") != "none")
        .map(|(name, facts)| {
            let asked = Asked::log_with(&name, &options_of(&facts));
            (name, facts, asked)
        })
        .collect();
    // The five easy logs, one for each family, are among them.
    for easy in [
        "iso8601.log",
        "datetime.log",
        "syslog.log",
        "access.log",
        "epoch.log",
    ] {
        assert!(logs.iter().any(|(name, _, _)| name == easy), "{easy}");
    }
    assert!(logs.len() >= 19, "{} logs", logs.len());
    logs
}

// ------------------------------------------------------------------- the forms

#[test]
fn the_first_and_the_last_time_of_every_log_read_in_the_form_of_the_file() {
    for (name, facts, asked) in logs_with_a_family() {
        for (written, iso) in [
            ("first_time", "first_time_iso"),
            ("last_time", "last_time_iso"),
        ] {
            let text = facts.text(written);
            assert_eq!(asked.iso(text), facts.text(iso), "{name}: {text}");
            // A file writes its own zone, or none.
            assert_eq!(asked.filled(text), None, "{name}: {text}");

            // The whole text is the timestamp.
            for nearly in [format!("{text} "), format!(" {text}"), format!("{text}x")] {
                assert_eq!(asked.message(&nearly), not_a_time(&nearly), "{name}");
            }
        }
    }
}

#[test]
fn what_a_time_writes_back_reads_as_the_same_time() {
    for (name, _, asked) in logs_with_a_family() {
        let totals = &asked.index.totals;
        for record in [&totals.first_record, &totals.last_record] {
            let time = record.as_ref().expect(&name).time;
            let text = time.to_iso(asked.index.zoned());
            assert_eq!(asked.time(&text).time, time, "{name}: {text}");
            assert_eq!(asked.iso(&text), text, "{name}");
            // What ends with `Z` has its zone, and what does not is in a file without one.
            assert_eq!(asked.filled(&text), None, "{name}: {text}");
        }
    }
}

#[test]
fn a_date_and_a_time_are_read() {
    let asked = Asked::log("datetime.log");
    for text in [
        "2026-03-14T09:16:05",
        "2026-03-14t09:16:05",
        "2026-03-14 09:16:05",
    ] {
        assert_eq!(asked.iso(text), "2026-03-14T09:16:05", "{text}");
    }
    // Without seconds.
    for text in ["2026-03-14T09:16", "2026-03-14t09:16", "2026-03-14 09:16"] {
        assert_eq!(asked.iso(text), "2026-03-14T09:16:00", "{text}");
    }
    // A fraction behind `.` and behind `,`, of 1 to 9 digits. The ninth is cut.
    assert_eq!(
        asked.iso("2026-03-14T09:16:05.607"),
        "2026-03-14T09:16:05.607"
    );
    assert_eq!(
        asked.iso("2026-03-14T09:16:05,607"),
        "2026-03-14T09:16:05.607"
    );
    assert_eq!(
        asked.iso("2026-03-14 09:16:05.6"),
        "2026-03-14T09:16:05.600"
    );
    assert_eq!(
        asked.iso("2026-03-14T09:16:05.607123999"),
        "2026-03-14T09:16:05.607123"
    );
    assert_eq!(
        asked.iso("2026-03-14T09:16:05,000000999"),
        "2026-03-14T09:16:05"
    );
    // Second 60 is the second after 59.
    assert_eq!(asked.iso("2026-03-14T23:59:60"), "2026-03-15T00:00:00");
    // A time outside the file is a time all the same.
    assert_eq!(asked.iso("2031-07-01T00:00"), "2031-07-01T00:00:00");
    assert_eq!(asked.filled("2026-03-14T09:16:05"), None);
}

#[test]
fn a_date_alone_is_midnight() {
    let asked = Asked::log("datetime.log");
    assert_eq!(asked.iso("2026-03-14"), "2026-03-14T00:00:00");
    assert_eq!(asked.iso("2024-02-29"), "2024-02-29T00:00:00");
    assert_eq!(asked.iso("1990-01-01"), "1990-01-01T00:00:00");
    assert_eq!(asked.iso("2100-12-31"), "2100-12-31T00:00:00");
}

#[test]
fn a_time_of_day_is_on_the_day_of_the_file() {
    let asked = Asked::log("datetime.log");
    assert_eq!(asked.iso("09:16"), "2026-03-14T09:16:00");
    assert_eq!(asked.iso("09:16:05"), "2026-03-14T09:16:05");
    assert_eq!(asked.iso("09:16:05.607"), "2026-03-14T09:16:05.607");
    assert_eq!(asked.iso("09:16:05,607123"), "2026-03-14T09:16:05.607123");
    // Before the first record and after the last: the day is the same.
    assert_eq!(asked.iso("00:00"), "2026-03-14T00:00:00");
    assert_eq!(asked.iso("23:59:59"), "2026-03-14T23:59:59");
    assert_eq!(asked.filled("09:16"), None);
}

// -------------------------------------------------------------------- the zone

#[test]
fn a_file_that_writes_z_reads_three_texts_as_one_time() {
    let asked = Asked::log("iso8601.log");
    let texts = [
        "2026-03-14T09:16:00Z",
        "2026-03-14T11:16:00+02:00",
        "2026-03-14T09:16:00",
    ];
    for text in texts {
        assert_eq!(asked.iso(text), "2026-03-14T09:16:00Z", "{text}");
        assert!(
            !matches!(asked.filled(text), Some(Zone::Offset(_))),
            "{text}"
        );
    }
    // Only the text without a zone was read in the zone of the file, which is UTC.
    assert_eq!(
        texts.map(|text| asked.filled(text)),
        [None, None, Some(Zone::Utc)]
    );

    assert_eq!(
        asked.iso("2026-03-14T04:16:00-0500"),
        "2026-03-14T09:16:00Z"
    );
    assert_eq!(asked.iso("2026-03-14 11:16+02"), "2026-03-14T09:16:00Z");
    assert_eq!(asked.iso("2026-03-14t09:16z"), "2026-03-14T09:16:00Z");
    assert_eq!(asked.iso("09:16"), "2026-03-14T09:16:00Z");
    assert_eq!(asked.iso("2026-03-14"), "2026-03-14T00:00:00Z");
}

#[test]
fn a_time_without_a_zone_is_read_in_the_offset_of_the_file() {
    let asked = Asked::log("access.log");
    // The file writes 09:15:02 +0200, and 09:16 means the 09:16 of the file.
    assert_eq!(asked.iso("09:16"), "2026-03-14T07:16:00Z");
    assert_eq!(asked.filled("09:16"), Some(Zone::Offset(120)));
    assert_eq!(asked.iso("2026-03-14T09:16:00"), "2026-03-14T07:16:00Z");
    assert_eq!(asked.filled("2026-03-14T09:16:00"), Some(Zone::Offset(120)));
    assert_eq!(asked.iso("2026-03-14"), "2026-03-13T22:00:00Z");
    assert_eq!(asked.filled("2026-03-14"), Some(Zone::Offset(120)));

    // With a zone, nothing is filled in.
    assert_eq!(asked.iso("2026-03-14T07:16:00Z"), "2026-03-14T07:16:00Z");
    assert_eq!(asked.filled("2026-03-14T07:16:00Z"), None);
    assert_eq!(
        asked.time("2026-03-14T07:16:00Z"),
        AskedTime {
            time: asked.time("09:16").time,
            filled_zone: None,
        }
    );

    // The form of the file with another zone than the file writes.
    assert_eq!(
        asked.iso("14/Mar/2026:09:16:00 +0000"),
        "2026-03-14T09:16:00Z"
    );
    assert_eq!(asked.filled("14/Mar/2026:09:16:00 +0000"), None);
}

#[test]
fn a_file_with_an_offset_in_iso_form() {
    let asked = Asked::log("iso-offset.log");
    let facts = Facts::of("iso-offset.log");
    assert_eq!(
        asked.iso(facts.text("first_time")),
        facts.text("first_time_iso")
    );
    assert_eq!(asked.filled(facts.text("first_time")), None);

    assert_eq!(asked.iso("11:15:03"), "2026-03-14T09:15:03Z");
    assert_eq!(asked.filled("11:15:03"), Some(Zone::Offset(120)));
    // The form of the file without its zone.
    assert_eq!(
        asked.iso("2026-03-14T11:15:02.123456"),
        facts.text("first_time_iso")
    );
    assert_eq!(
        asked.filled("2026-03-14T11:15:02.123456"),
        Some(Zone::Offset(120))
    );
}

#[test]
fn an_epoch_time_and_an_iso_time_are_one_time() {
    let asked = Asked::log("epoch.log");
    assert_eq!(asked.iso("1773479705640"), "2026-03-14T09:15:05.640Z");
    assert_eq!(
        asked.time("1773479705640").time,
        asked.time("2026-03-14T09:15:05.640").time
    );
    // An epoch time is UTC and needs nothing.
    assert_eq!(asked.filled("1773479705640"), None);
    assert_eq!(asked.filled("2026-03-14T09:15:05.640"), Some(Zone::Utc));

    // Seconds are read in a file of milliseconds too.
    assert_eq!(asked.iso("1773479705"), "2026-03-14T09:15:05Z");
    assert_eq!(asked.iso("1773479705.64"), "2026-03-14T09:15:05.640Z");
    assert_eq!(
        asked.iso("2026-03-14T11:15:05.640+02:00"),
        "2026-03-14T09:15:05.640Z"
    );
    assert_eq!(asked.iso("09:16"), "2026-03-14T09:16:00Z");
}

#[test]
fn a_zone_is_refused_in_a_file_whose_times_have_none() {
    let asked = Asked::log("datetime.log");
    assert_eq!(
        asked.message("2026-03-14T09:16:00Z"),
        "\"2026-03-14T09:16:00Z\" has a zone, and the times of the file have none. Write the \
         time without a zone"
    );
    // In the form of the file too.
    for text in [
        "2026-03-14T09:16:00+02:00",
        "2026-03-14 09:16+0200",
        "2026-03-14 09:16:00 +02:00",
        "2026-03-14 09:16:00.250Z",
    ] {
        assert_eq!(
            asked.message(text),
            format!(
                "{text:?} has a zone, and the times of the file have none. Write the time \
                 without a zone"
            )
        );
    }

    let asked = Asked::log_with("syslog.log", &year(2026));
    assert_eq!(
        asked.message("2026-03-14T09:16:00Z"),
        "\"2026-03-14T09:16:00Z\" has a zone, and the times of the file have none. Write the \
         time without a zone"
    );
}

#[test]
fn a_file_of_one_day_in_utc_is_two_days_in_its_own_zone() {
    // From 21:50 to 22:10 in UTC, all on 14 March.
    let asked = Asked::made(
        "late-evening.log",
        "2026-03-14T23:50:00+02:00 INFO one\n\
         2026-03-15T00:00:00+02:00 INFO two\n\
         2026-03-15T00:10:00+02:00 INFO three\n",
        &NO_OPTIONS,
    );
    assert_eq!(asked.index.zone(), Some(Zone::Offset(120)));
    let totals = &asked.index.totals;
    assert_eq!(
        totals.first_record.as_ref().unwrap().time.to_iso(true),
        "2026-03-14T21:50:00Z"
    );
    assert_eq!(
        totals.last_record.as_ref().unwrap().time.to_iso(true),
        "2026-03-14T22:10:00Z"
    );

    assert_eq!(
        asked.message("23:55"),
        "\"23:55\" has no date, and the file covers 2026-03-14 to 2026-03-15. Write the date \
         too, as in 2026-03-14T23:55"
    );
    // With the date, as the message says.
    assert_eq!(asked.iso("2026-03-14T23:55"), "2026-03-14T21:55:00Z");
    assert_eq!(asked.iso("2026-03-15T00:05"), "2026-03-14T22:05:00Z");
}

#[test]
fn a_file_of_two_days_in_utc_is_one_day_in_its_own_zone() {
    // From 23:30 on 14 March to 00:30 on 15 March in UTC.
    let asked = Asked::made(
        "after-midnight.log",
        "2026-03-15T01:30:00+02:00 INFO one\n\
         2026-03-15T02:00:00+02:00 INFO two\n\
         2026-03-15T02:30:00+02:00 INFO three\n",
        &NO_OPTIONS,
    );
    let totals = &asked.index.totals;
    assert_eq!(
        totals.first_record.as_ref().unwrap().time.to_iso(true),
        "2026-03-14T23:30:00Z"
    );
    assert_eq!(
        totals.last_record.as_ref().unwrap().time.to_iso(true),
        "2026-03-15T00:30:00Z"
    );

    assert_eq!(asked.iso("01:45"), "2026-03-14T23:45:00Z");
    assert_eq!(asked.filled("01:45"), Some(Zone::Offset(120)));
    assert_eq!(asked.iso("02:15"), "2026-03-15T00:15:00Z");
}

#[test]
fn a_file_that_starts_at_2210_utc_and_writes_an_offset_starts_on_the_next_day() {
    let asked = Asked::made(
        "starts-at-2210-utc.log",
        "2026-03-15T00:10:00+02:00 INFO one\n\
         2026-03-15T00:15:00+02:00 INFO two\n\
         2026-03-15T00:20:00+02:00 INFO three\n",
        &NO_OPTIONS,
    );
    let first = asked.index.totals.first_record.as_ref().unwrap();
    assert_eq!(first.time.to_iso(true), "2026-03-14T22:10:00Z");
    // 00:12 is on 15 March for the file, and still on 14 March in UTC.
    assert_eq!(asked.iso("00:12"), "2026-03-14T22:12:00Z");
    assert_eq!(asked.iso("12:00"), "2026-03-15T10:00:00Z");

    // West of UTC it is the other way round: 22:00 on 14 March is 03:00 on 15 March.
    let asked = Asked::made(
        "west-of-utc.log",
        "2026-03-14T22:00:00-05:00 INFO one\n\
         2026-03-14T22:30:00-05:00 INFO two\n\
         2026-03-14T23:00:00-05:00 INFO three\n",
        &NO_OPTIONS,
    );
    let first = asked.index.totals.first_record.as_ref().unwrap();
    assert_eq!(first.time.to_iso(true), "2026-03-15T03:00:00Z");
    assert_eq!(asked.iso("22:45"), "2026-03-15T03:45:00Z");
    assert_eq!(asked.filled("22:45"), Some(Zone::Offset(-300)));
    assert_eq!(asked.iso("2026-03-14"), "2026-03-14T05:00:00Z");
}

// --------------------------------------------------------- the day and the year

#[test]
fn a_time_of_day_is_refused_in_a_file_of_two_days() {
    let asked = Asked::log("two-days.log");
    let facts = Facts::of("two-days.log");
    let (first_day, last_day) = (facts.text("first_day"), facts.text("last_day"));
    assert_ne!(first_day, last_day);
    assert_eq!(
        asked.message("23:59"),
        format!(
            "\"23:59\" has no date, and the file covers {first_day} to {last_day}. Write the \
             date too, as in {first_day}T23:59"
        )
    );
    assert_eq!(
        asked.message("00:01:30.5"),
        "\"00:01:30.5\" has no date, and the file covers 2026-03-14 to 2026-03-15. Write the \
         date too, as in 2026-03-14T00:01:30.5"
    );

    // A date and a time are read, on both days.
    assert_eq!(asked.iso("2026-03-14T23:59"), "2026-03-14T23:59:00");
    assert_eq!(asked.iso("2026-03-15 00:01"), "2026-03-15T00:01:00");
    assert_eq!(asked.iso("2026-03-15"), "2026-03-15T00:00:00");
}

#[test]
fn a_syslog_time_gets_the_year_of_the_file() {
    let asked = Asked::log_with("syslog.log", &year(2026));
    assert_eq!(asked.iso("Mar 14 09:16:00"), "2026-03-14T09:16:00");
    // The file has one year, so a time outside it gets that year too.
    assert_eq!(asked.iso("Jan  1 00:00:00"), "2026-01-01T00:00:00");
    assert_eq!(asked.iso("Dec 31 23:59:59"), "2026-12-31T23:59:59");
    // The other forms say the year, or take the day of the file.
    assert_eq!(asked.iso("2026-03-14 09:16"), "2026-03-14T09:16:00");
    assert_eq!(asked.iso("09:16"), "2026-03-14T09:16:00");

    let asked = Asked::log_with("syslog.log", &year(2025));
    assert_eq!(asked.iso("Mar 14 09:16:00"), "2025-03-14T09:16:00");
}

#[test]
fn a_syslog_time_across_new_year_gets_the_year_that_puts_it_in_the_file() {
    let asked = Asked::log_with("syslog-newyear.log", &year(2027));
    // Inside the file, on both sides of midnight.
    assert_eq!(asked.iso("Dec 31 23:59:00"), "2026-12-31T23:59:00");
    assert_eq!(asked.iso("Jan  1 00:00:00"), "2027-01-01T00:00:00");
    // The first and the last record are inside too.
    assert_eq!(asked.iso("Dec 31 23:58:07"), "2026-12-31T23:58:07");
    assert_eq!(asked.iso("Jan  1 00:03:12"), "2027-01-01T00:03:12");
    // After the last record, and before the first: the year that is nearest.
    assert_eq!(asked.iso("Jan  2 00:00:00"), "2027-01-02T00:00:00");
    assert_eq!(asked.iso("Dec 30 12:00:00"), "2026-12-30T12:00:00");
    assert_eq!(asked.iso("Jan  1 00:03:13"), "2027-01-01T00:03:13");
    assert_eq!(asked.iso("Dec 31 23:58:06"), "2026-12-31T23:58:06");
    // Half a year away. 30 June is 185 days before the first record in 2026 and 180 days
    // after the last in 2027. 5 July is 180 days before and 185 days after.
    assert_eq!(asked.iso("Jun 30 00:00:00"), "2027-06-30T00:00:00");
    assert_eq!(asked.iso("Jul  5 00:00:00"), "2026-07-05T00:00:00");

    assert_eq!(
        asked.message("23:59"),
        "\"23:59\" has no date, and the file covers 2026-12-31 to 2027-01-01. Write the date \
         too, as in 2026-12-31T23:59"
    );
}

#[test]
fn a_leap_day_is_read_in_a_leap_year_and_refused_in_another() {
    let data = "Feb 28 23:00:00 demo-host job[7]: INFO one\n\
                Feb 29 12:30:00 demo-host job[7]: INFO two\n\
                Mar  1 01:00:00 demo-host job[7]: INFO three\n";

    let asked = Asked::made("leap-day-2024.log", data, &year(2024));
    assert_eq!(asked.index.totals.records, 3);
    assert_eq!(asked.iso("Feb 29 12:00:00"), "2024-02-29T12:00:00");

    // In 2026 the line of 29 February is no record, and the day is no day.
    let asked = Asked::made("leap-day-2026.log", data, &year(2026));
    assert_eq!(asked.index.totals.records, 2);
    assert_eq!(
        asked.message("Feb 29 12:00:00"),
        "\"Feb 29 12:00:00\" is not a time: 2026-02-29 does not exist"
    );
    assert_eq!(asked.iso("Feb 28 12:00:00"), "2026-02-28T12:00:00");
}

#[test]
fn a_leap_day_that_exists_in_no_year_of_the_file_names_every_year() {
    // 2026 and 2027 have no 29 February.
    let asked = Asked::made(
        "two-years-without-a-leap-day.log",
        "Dec 31 23:00:00 demo-host job[7]: INFO one\n\
         Jan  1 00:30:00 demo-host job[7]: INFO two\n\
         Jan  1 01:00:00 demo-host job[7]: INFO three\n",
        &year(2027),
    );
    assert_eq!(
        asked.message("Feb 29 12:00:00"),
        "\"Feb 29 12:00:00\" is not a time: 2026-02-29 and 2027-02-29 do not exist"
    );

    // From December 2027 into 2028, the day exists in one year, far from the file.
    let asked = Asked::made(
        "into-a-leap-year.log",
        "Dec 31 23:00:00 demo-host job[7]: INFO one\n\
         Jan  1 00:30:00 demo-host job[7]: INFO two\n\
         Jan  1 01:00:00 demo-host job[7]: INFO three\n",
        &year(2028),
    );
    assert_eq!(asked.iso("Feb 29 12:00:00"), "2028-02-29T12:00:00");
}

// ------------------------------------------------------------------ the errors

#[test]
fn a_text_that_is_none_of_the_four_forms_is_not_a_time() {
    let asked = Asked::log("datetime.log");
    assert_eq!(
        asked.message("noon"),
        "\"noon\" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
         2026-03-14 11:52, 2026-03-14 or 11:52"
    );
    assert_eq!(
        asked.message(""),
        "\"\" is not a time. Write it as the file does, or as 2026-03-14T11:52:02, \
         2026-03-14 11:52, 2026-03-14 or 11:52"
    );

    // Text that is nearly a time.
    for text in [
        " 09:16",
        "09:16 ",
        " 2026-03-14 09:16:05",
        "2026-03-14 09:16:05 ",
        " 2026-03-14T09:16:05",
        "2026-03-14T09:16:05 ",
        "2026-03-14T",
        "2026-03-14 11",
        "11:5",
        "11:52:",
        "11:52:02.",
        "2026-3-14",
        "11:52Z",
        "2026-03-14Z",
        // The form of another family.
        "Mar 14 09:16:00",
        "14/Mar/2026:09:16:00 +0200",
        "1773479705640",
        "2026/03/14",
        "14.03.2026 09:16",
        "9:16",
        "09:16 AM",
        "2026-03-14T09:16:05.1234567890",
    ] {
        assert_eq!(asked.message(text), not_a_time(text));
    }
}

#[test]
fn a_day_or_a_time_that_does_not_exist_names_the_part() {
    let asked = Asked::log("datetime.log");
    let message = |text: &str, why: &str| {
        assert_eq!(
            asked.message(text),
            format!("{text:?} is not a time: {why}")
        );
    };

    assert_eq!(
        asked.message("2026-02-30"),
        "\"2026-02-30\" is not a time: 2026-02-30 does not exist"
    );
    assert_eq!(
        asked.message("25:00"),
        "\"25:00\" is not a time: the hour is 00 to 23"
    );
    assert_eq!(
        asked.message("1989-12-31"),
        "\"1989-12-31\" is not a time: the year is 1990 to 2100"
    );

    message("2026-02-29", "2026-02-29 does not exist");
    message("2026-04-31T10:00", "2026-04-31 does not exist");
    message("2026-13-01 10:00", "2026-13-01 does not exist");
    message("2026-00-10", "2026-00-10 does not exist");
    message("2026-03-00", "2026-03-00 does not exist");
    message("2026-03-32", "2026-03-32 does not exist");
    // The form of the file with a day that does not exist.
    message("2026-02-30 09:16:05", "2026-02-30 does not exist");
    message("2100-02-29", "2100-02-29 does not exist");

    message("24:00", "the hour is 00 to 23");
    message("2026-03-14T24:00:00", "the hour is 00 to 23");
    message("11:60", "the minute is 00 to 59");
    message("2026-03-14 11:60", "the minute is 00 to 59");
    message("11:52:61", "the second is 00 to 60");
    message("2026-03-14T11:52:61.5", "the second is 00 to 60");

    message("2101-01-01T00:00:00", "the year is 1990 to 2100");
    message("0000-00-00", "the year is 1990 to 2100");
    message("1989-12-31 23:59:59", "the year is 1990 to 2100");

    // The first part that is wrong is named: the year, the day, the hour, the minute, the
    // second.
    message("1989-02-30T25:61:61", "the year is 1990 to 2100");
    message("2026-02-30T25:61:61", "2026-02-30 does not exist");
    message("2026-02-28T25:61:61", "the hour is 00 to 23");
    message("2026-02-28T23:61:61", "the minute is 00 to 59");
    message("2026-02-28T23:59:61", "the second is 00 to 60");
    // A part that is wrong is said before the zone that the file does not have.
    message("2026-02-30T10:00:00Z", "2026-02-30 does not exist");
}

#[test]
fn a_file_without_timestamps_has_no_times_to_ask_for() {
    let asked = Asked::log("no-timestamps.txt");
    for text in ["11:52", "2026-03-14T11:52:02", "noon", ""] {
        assert_eq!(
            asked.message(text),
            "../testdata/no-timestamps.txt has no timestamps that liepa-log found, so it has \
             no times to ask for. Pass a time format, or read the file by lines"
        );
    }

    // An empty file has none either.
    let asked = Asked::made("empty.log", "", &NO_OPTIONS);
    assert_eq!(
        asked.message("11:52"),
        format!(
            "{} has no timestamps that liepa-log found, so it has no times to ask for. Pass \
             a time format, or read the file by lines",
            asked.path.display()
        )
    );
}

#[test]
fn a_file_with_a_format_and_no_record_has_no_times_to_ask_for() {
    let asked = Asked::log_with("datetime.log", &time_format("syslog@start"));
    assert_eq!(asked.index.totals.records, 0);
    for text in ["11:52", "Mar 14 09:16:00", "noon"] {
        assert_eq!(
            asked.message(text),
            "../testdata/datetime.log has no line with a timestamp of the format \
             syslog@start, so it has no times to ask for. Pass another time format, or read \
             the file by lines"
        );
    }
}

// ------------------------------------------------------------- the zone of a file

#[test]
fn the_zone_of_a_file_is_the_zone_of_its_example() {
    let zone = |name: &str| {
        let index = Asked::log(name).index;
        (index.zone(), index.zoned())
    };
    assert_eq!(zone("datetime.log"), (Some(Zone::None), false));
    assert_eq!(zone("iso8601.log"), (Some(Zone::Utc), true));
    assert_eq!(zone("epoch.log"), (Some(Zone::Utc), true));
    assert_eq!(zone("access.log"), (Some(Zone::Offset(120)), true));
    assert_eq!(zone("iso-offset.log"), (Some(Zone::Offset(120)), true));
    // No timestamp was seen.
    assert_eq!(zone("no-timestamps.txt"), (None, false));
    let index = Asked::log_with("datetime.log", &time_format("syslog@start")).index;
    assert_eq!((index.zone(), index.zoned()), (None, false));
}

#[test]
fn records_outside_the_sample_give_the_zone_that_a_time_is_read_in() {
    // 300 KB of text with three records after the first 100 KB. The sample is the first
    // 64 KB, 64 KB around the middle and the last 64 KB, and none of them holds a record.
    let filler = "filler line with no time in it, to fill the blocks of the sample\n";
    let mut data = String::new();
    while data.len() < 100 * 1024 {
        data.push_str(filler);
    }
    for second in 0..3 {
        data.push_str(&format!(
            "2026-03-14T11:15:0{second}+02:00 INFO record {second}\n"
        ));
    }
    while data.len() < 300 * 1024 {
        data.push_str(filler);
    }
    let asked = Asked::made(
        "records-outside-the-sample.log",
        &data,
        &time_format("iso8601@start"),
    );
    assert_eq!(asked.index.detection.example, None);
    assert_eq!(asked.index.zone(), Some(Zone::Offset(120)));

    assert_eq!(asked.iso("11:15:01"), "2026-03-14T09:15:01Z");
    assert_eq!(asked.filled("11:15:01"), Some(Zone::Offset(120)));
    fs::remove_file(&asked.path).unwrap();
}
