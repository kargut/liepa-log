//! The five families of timestamps: what each parser reads, and what it refuses.
//!
//! Each family has a table of cases. A case is a line, the place where the parser starts,
//! and what it must say: the time written back as ISO text, the zone as written and the
//! bytes used, or nothing.

use liepa_log_core::{Family, Timestamp, When, Zone, parse_timestamp};

// ------------------------------------------------------------------ the cases

struct Case {
    line: &'static str,
    at: usize,
    expect: Expect,
}

enum Expect {
    /// The time as ISO text, with `Z` when a zone was written. Then the zone and the bytes.
    Read(&'static str, Zone, usize),
    /// The parser reads a timestamp without a year, and it is no time in the year of the
    /// table.
    NoTime,
    /// The bytes are not a timestamp of the family.
    Refused,
}

const fn read(line: &'static str, at: usize, iso: &'static str, zone: Zone, len: usize) -> Case {
    Case {
        line,
        at,
        expect: Expect::Read(iso, zone, len),
    }
}

const fn no_time(line: &'static str, at: usize) -> Case {
    Case {
        line,
        at,
        expect: Expect::NoTime,
    }
}

const fn refused(line: &'static str, at: usize) -> Case {
    Case {
        line,
        at,
        expect: Expect::Refused,
    }
}

const NO: Zone = Zone::None;
const UTC: Zone = Zone::Utc;

/// An offset in minutes east of UTC.
const fn off(minutes: i16) -> Zone {
    Zone::Offset(minutes)
}

/// What a parser said, in the words of a case.
#[derive(Debug, PartialEq)]
enum Said {
    Read(String, Zone, usize),
    NoTime,
    Refused,
}

fn said(timestamp: Option<Timestamp>, year: i32) -> Said {
    let Some(timestamp) = timestamp else {
        return Said::Refused;
    };
    let time = match timestamp.when {
        When::Time(time) => Some(time),
        When::NoYear(parts) => parts.in_year(year),
    };
    match time {
        Some(time) => Said::Read(
            time.to_iso(timestamp.zone != Zone::None),
            timestamp.zone,
            timestamp.len,
        ),
        None => Said::NoTime,
    }
}

/// Runs every case of a table and names all that are wrong. `year` is the year of a
/// timestamp that has none.
fn check(family: Family, year: i32, cases: &[Case]) {
    let mut wrong = Vec::new();
    for case in cases {
        let expected = match case.expect {
            Expect::Read(iso, zone, len) => Said::Read(iso.to_string(), zone, len),
            Expect::NoTime => Said::NoTime,
            Expect::Refused => Said::Refused,
        };
        let got = said(parse_timestamp(family, case.line.as_bytes(), case.at), year);
        if got != expected {
            wrong.push(format!(
                "  {:?} at {}: expected {expected:?}, got {got:?}",
                case.line, case.at
            ));
        }
    }
    println!("{}, year {year}: {} cases", family.name(), cases.len());
    assert!(
        wrong.is_empty(),
        "{} of {} {} cases are wrong:\n{}",
        wrong.len(),
        cases.len(),
        family.name(),
        wrong.join("\n")
    );
}

// -------------------------------------------------------------------- iso8601

// A table keeps one case on a line where it fits, so rustfmt leaves the tables alone.
#[rustfmt::skip]
const ISO8601: &[Case] = &[
    // Every form of the table.
    read("2026-03-14T09:15:02", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14t09:15:02", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02.5", 0, "2026-03-14T09:15:02.500", NO, 21),
    read("2026-03-14T09:15:02,123", 0, "2026-03-14T09:15:02.123", NO, 23),
    read("2026-03-14T09:15:02.123456", 0, "2026-03-14T09:15:02.123456", NO, 26),
    read("2026-03-14T09:15:02Z", 0, "2026-03-14T09:15:02Z", UTC, 20),
    read("2026-03-14T09:15:02z", 0, "2026-03-14T09:15:02Z", UTC, 20),
    read("2026-03-14T09:15:02+02:00", 0, "2026-03-14T07:15:02Z", off(120), 25),
    read("2026-03-14T09:15:02+0200", 0, "2026-03-14T07:15:02Z", off(120), 24),
    read("2026-03-14T09:15:02+02", 0, "2026-03-14T07:15:02Z", off(120), 22),
    read("2026-03-14T09:15:02-05:00", 0, "2026-03-14T14:15:02Z", off(-300), 25),
    read("2026-03-14T09:15:02+0230", 0, "2026-03-14T06:45:02Z", off(150), 24),
    read("2026-03-14T09:15:02+02:30", 0, "2026-03-14T06:45:02Z", off(150), 25),
    read("2026-03-14T09:15:02+00:00", 0, "2026-03-14T09:15:02Z", off(0), 25),
    read("2026-03-14T09:15:02.123Z", 0, "2026-03-14T09:15:02.123Z", UTC, 24),
    read("2026-03-14T09:15:02,123456+02:00", 0, "2026-03-14T07:15:02.123456Z", off(120), 32),
    // The first timestamp of testdata/iso8601.log and of testdata/iso-offset.log.
    read(
        "2026-03-14T09:15:03.482Z INFO order-service Starting order-service 2.4.1 on app-1.example.com",
        0,
        "2026-03-14T09:15:03.482Z",
        UTC,
        24,
    ),
    read(
        "2026-03-14T11:15:02.123456+02:00 INFO Started",
        0,
        "2026-03-14T09:15:02.123456Z",
        off(120),
        32,
    ),
    // A zone moves the time over midnight, over the end of a month and over New Year.
    read("2026-03-14T00:30:00+02:00", 0, "2026-03-13T22:30:00Z", off(120), 25),
    read("2026-03-14T23:30:00-02:00", 0, "2026-03-15T01:30:00Z", off(-120), 25),
    read("2026-03-01T00:30:00+02:00", 0, "2026-02-28T22:30:00Z", off(120), 25),
    read("2024-03-01T00:30:00+02:00", 0, "2024-02-29T22:30:00Z", off(120), 25),
    read("2026-01-31T23:30:00-05:00", 0, "2026-02-01T04:30:00Z", off(-300), 25),
    read("2026-01-01T00:30:00+02:00", 0, "2025-12-31T22:30:00Z", off(120), 25),
    read("2025-12-31T23:30:00-01:00", 0, "2026-01-01T00:30:00Z", off(-60), 25),
    // The fraction is cut after six digits and never rounded.
    read("2026-03-14T09:15:02.123456789", 0, "2026-03-14T09:15:02.123456", NO, 29),
    read("2026-03-14T09:15:02.9999999", 0, "2026-03-14T09:15:02.999999", NO, 27),
    read("2026-03-14T09:15:02.999999999Z", 0, "2026-03-14T09:15:02.999999Z", UTC, 30),
    read("2026-03-14T09:15:02.120", 0, "2026-03-14T09:15:02.120", NO, 23),
    read("2026-03-14T09:15:02.000", 0, "2026-03-14T09:15:02", NO, 23),
    refused("2026-03-14T09:15:02.1234567890", 0),
    // A full stop or a comma with no digit after it is not a fraction.
    read("2026-03-14T09:15:02. Done", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02,INFO", 0, "2026-03-14T09:15:02", NO, 19),
    // Second 60 is the second after 59.
    read("2026-03-14T09:15:60", 0, "2026-03-14T09:16:00", NO, 19),
    read("2026-12-31T23:59:60Z", 0, "2027-01-01T00:00:00Z", UTC, 20),
    read("2026-12-31T23:59:60.500Z", 0, "2027-01-01T00:00:00.500Z", UTC, 24),
    refused("2026-03-14T09:15:61", 0),
    // The edges of the valid years. The year as written decides, not the year in UTC.
    refused("1989-12-31T23:59:59", 0),
    read("1990-01-01T00:00:00", 0, "1990-01-01T00:00:00", NO, 19),
    read("2100-12-31T23:59:59.999999", 0, "2100-12-31T23:59:59.999999", NO, 26),
    refused("2101-01-01T00:00:00", 0),
    read("1990-01-01T00:00:00+02:00", 0, "1989-12-31T22:00:00Z", off(120), 25),
    refused("1989-12-31T23:00:00-02:00", 0),
    // Days that exist and days that do not.
    read("2024-02-29T12:00:00", 0, "2024-02-29T12:00:00", NO, 19),
    refused("2026-02-29T12:00:00", 0),
    refused("2100-02-29T12:00:00", 0),
    refused("2026-04-31T12:00:00", 0),
    // An offset of 18 hours is the last one. What is not a zone leaves a time without one.
    read("2026-03-14T09:15:02+18:00", 0, "2026-03-13T15:15:02Z", off(1080), 25),
    read("2026-03-14T09:15:02-18:00", 0, "2026-03-15T03:15:02Z", off(-1080), 25),
    read("2026-03-14T09:15:02+18:01", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02+19", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02+1900", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02+0260", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02+020", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02+02000", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02+", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02-x", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02Zulu", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14T09:15:02 +02:00", 0, "2026-03-14T09:15:02", NO, 19),
    // Minutes that are not minutes leave the hours as the zone.
    read("2026-03-14T09:15:02+02:60", 0, "2026-03-14T07:15:02Z", off(120), 22),
    read("2026-03-14T09:15:02+02:3", 0, "2026-03-14T07:15:02Z", off(120), 22),
    read("2026-03-14T09:15:02+02:301", 0, "2026-03-14T07:15:02Z", off(120), 22),
    read("2026-03-14T09:15:02Z, started", 0, "2026-03-14T09:15:02Z", UTC, 20),
    // A place that is not 0, and the very end of the line.
    read("[2026-03-14T09:15:02.123] started", 1, "2026-03-14T09:15:02.123", NO, 23),
    read("level=info ts=2026-03-14T09:15:02Z", 14, "2026-03-14T09:15:02Z", UTC, 20),
    refused("level=info ts=2026-03-14T09:15:02Z", 13),
    // The longest form. The shortest is the first case.
    read("2026-03-14T09:15:02.123456789+02:00", 0, "2026-03-14T07:15:02.123456Z", off(120), 35),
    // What is refused.
    refused("2026-03-14T09:15:0x", 0),
    refused("2026-03-14T09:15:021", 0),
    refused("2o26-03-14T09:15:02", 0),
    refused("+026-03-14T09:15:02", 0),
    refused("2026-00-14T09:15:02", 0),
    refused("2026-13-14T09:15:02", 0),
    refused("2026-03-00T09:15:02", 0),
    refused("2026-03-32T09:15:02", 0),
    refused("2026-03-14T24:00:00", 0),
    refused("2026-03-14T09:60:00", 0),
    refused("2026-03-14T09:15", 0),
    refused("2026-03-14T09:15:0", 0),
    refused("", 0),
    refused("2026-03-14T09:15:02", 1),
    refused("2026-03-14T09:15:02", 19),
    refused("2026-03-14T09:15:02", 20),
    refused("2026-03-14 09:15:02", 0),
    refused("2026/03/14T09:15:02", 0),
    refused("2026-03-14T09.15.02", 0),
    refused(" 2026-03-14T09:15:02", 0),
];

#[test]
fn iso8601_reads_its_forms() {
    check(Family::Iso8601, 2026, ISO8601);
}

// ------------------------------------------------------------------- datetime

#[rustfmt::skip]
const DATETIME: &[Case] = &[
    // Every form of the table.
    read("2026-03-14 09:15:02", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026/03/14 09:15:02", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14 09:15:02.5", 0, "2026-03-14T09:15:02.500", NO, 21),
    read("2026-03-14 09:15:02,123", 0, "2026-03-14T09:15:02.123", NO, 23),
    read("2026/03/14 09:15:02.123456", 0, "2026-03-14T09:15:02.123456", NO, 26),
    read("2026-03-14 09:15:02Z", 0, "2026-03-14T09:15:02Z", UTC, 20),
    read("2026-03-14 09:15:02 Z", 0, "2026-03-14T09:15:02Z", UTC, 21),
    read("2026-03-14 09:15:02 z", 0, "2026-03-14T09:15:02Z", UTC, 21),
    read("2026-03-14 09:15:02+02:00", 0, "2026-03-14T07:15:02Z", off(120), 25),
    read("2026-03-14 09:15:02 +02:00", 0, "2026-03-14T07:15:02Z", off(120), 26),
    read("2026-03-14 09:15:02+0200", 0, "2026-03-14T07:15:02Z", off(120), 24),
    read("2026-03-14 09:15:02 +0200", 0, "2026-03-14T07:15:02Z", off(120), 25),
    read("2026-03-14 09:15:02+02", 0, "2026-03-14T07:15:02Z", off(120), 22),
    read("2026-03-14 09:15:02 +02", 0, "2026-03-14T07:15:02Z", off(120), 23),
    read("2026-03-14 09:15:02 +0230", 0, "2026-03-14T06:45:02Z", off(150), 25),
    read("2026-03-14 09:15:02 +02:30", 0, "2026-03-14T06:45:02Z", off(150), 26),
    read("2026-03-14 09:15:02.123+02:00", 0, "2026-03-14T07:15:02.123Z", off(120), 29),
    read("2026-03-14 09:15:02,123 -0500", 0, "2026-03-14T14:15:02.123Z", off(-300), 29),
    // The text after the space is not a zone.
    read("2026-03-14 09:15:02 INFO", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14 09:15:02.123 INFO Started", 0, "2026-03-14T09:15:02.123", NO, 23),
    read("2026-03-14 09:15:02 Zone 4 is ready", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14 09:15:02 -5 retries left", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14 09:15:02 +1900", 0, "2026-03-14T09:15:02", NO, 19),
    read("2026-03-14 09:15:02  +0200", 0, "2026-03-14T09:15:02", NO, 19),
    // The first timestamp of testdata/datetime.log, nginx-error.log, bracket.log and
    // level-first.log.
    read(
        "2026-03-14 09:15:01,207 [main] INFO  Starting invoice-import 1.7.0",
        0,
        "2026-03-14T09:15:01.207",
        NO,
        23,
    ),
    read(
        "2026/03/14 09:15:02 [notice] 4312#0: worker process 4313 started",
        0,
        "2026-03-14T09:15:02",
        NO,
        19,
    ),
    read("[2026-03-14 09:15:02] INFO Started in 640 ms", 1, "2026-03-14T09:15:02", NO, 19),
    read("INFO  2026-03-14 09:15:02.123 Started", 6, "2026-03-14T09:15:02.123", NO, 23),
    // A zone moves the time over midnight, over the end of a month and over New Year.
    read("2026-03-14 00:30:00 +0200", 0, "2026-03-13T22:30:00Z", off(120), 25),
    read("2026-03-01 00:30:00 +0200", 0, "2026-02-28T22:30:00Z", off(120), 25),
    read("2026-01-01 00:30:00 +0200", 0, "2025-12-31T22:30:00Z", off(120), 25),
    read("2025-12-31 23:30:00 -0100", 0, "2026-01-01T00:30:00Z", off(-60), 25),
    // The fraction is cut after six digits and never rounded.
    read("2026-03-14 09:15:02.123456789", 0, "2026-03-14T09:15:02.123456", NO, 29),
    read("2026-03-14 09:15:02,9999999", 0, "2026-03-14T09:15:02.999999", NO, 27),
    refused("2026-03-14 09:15:02.1234567890", 0),
    read("2026-03-14 09:15:02. Done", 0, "2026-03-14T09:15:02", NO, 19),
    // Second 60 is the second after 59.
    read("2026-03-14 09:15:60", 0, "2026-03-14T09:16:00", NO, 19),
    read("2026-12-31 23:59:60", 0, "2027-01-01T00:00:00", NO, 19),
    refused("2026-03-14 09:15:61", 0),
    // The edges of the valid years.
    refused("1989-12-31 23:59:59", 0),
    read("1990-01-01 00:00:00", 0, "1990-01-01T00:00:00", NO, 19),
    read("2100-12-31 23:59:59.999999", 0, "2100-12-31T23:59:59.999999", NO, 26),
    refused("2101-01-01 00:00:00", 0),
    // Days that exist and days that do not.
    read("2024-02-29 12:00:00", 0, "2024-02-29T12:00:00", NO, 19),
    refused("2026-02-29 12:00:00", 0),
    refused("2100/02/29 12:00:00", 0),
    refused("2026-04-31 12:00:00", 0),
    // A place that is not 0, and the very end of the line.
    read("ts 2026-03-14 09:15:02", 3, "2026-03-14T09:15:02", NO, 19),
    read("ts 2026-03-14 09:15:02 +0200", 3, "2026-03-14T07:15:02Z", off(120), 25),
    refused("ts 2026-03-14 09:15:02", 2),
    // The longest form. The shortest is the first case.
    read("2026-03-14 09:15:02.123456789 +02:00", 0, "2026-03-14T07:15:02.123456Z", off(120), 36),
    // What is refused.
    refused("2026-03-14 09:15:0x", 0),
    refused("2026-03-14 09:15:021", 0),
    refused("2o26-03-14 09:15:02", 0),
    refused("2026-00-14 09:15:02", 0),
    refused("2026-13-14 09:15:02", 0),
    refused("2026-03-00 09:15:02", 0),
    refused("2026-03-32 09:15:02", 0),
    refused("2026-03-14 24:00:00", 0),
    refused("2026-03-14 09:60:00", 0),
    refused("2026-03-14 09:15", 0),
    refused("", 0),
    refused("2026-03-14 09:15:02", 1),
    refused("2026-03-14 09:15:02", 19),
    refused("2026-03-14 09:15:02", 20),
    refused("2026-03-14T09:15:02", 0),
    refused("2026/03-14 09:15:02", 0),
    refused("2026-03/14 09:15:02", 0),
    refused("2026.03.14 09:15:02", 0),
    refused("2026-03-14  09:15:02", 0),
];

#[test]
fn datetime_reads_its_forms() {
    check(Family::Datetime, 2026, DATETIME);
}

// --------------------------------------------------------------------- syslog

#[rustfmt::skip]
const SYSLOG_2026: &[Case] = &[
    // Every form of the table.
    read("Mar 14 09:15:02", 0, "2026-03-14T09:15:02", NO, 15),
    read("Mar  4 09:15:02", 0, "2026-03-04T09:15:02", NO, 15),
    read("Mar 04 09:15:02", 0, "2026-03-04T09:15:02", NO, 15),
    // The first timestamp of testdata/syslog.log.
    read(
        "Mar 14 09:15:04 demo-host backupd[4312]: INFO Started in 640 ms",
        0,
        "2026-03-14T09:15:04",
        NO,
        15,
    ),
    // Every month, at its first second or its last.
    read("Jan  1 00:00:00", 0, "2026-01-01T00:00:00", NO, 15),
    read("Feb 28 23:59:59", 0, "2026-02-28T23:59:59", NO, 15),
    read("Mar 31 23:59:59", 0, "2026-03-31T23:59:59", NO, 15),
    read("Apr 30 23:59:59", 0, "2026-04-30T23:59:59", NO, 15),
    read("May 31 23:59:59", 0, "2026-05-31T23:59:59", NO, 15),
    read("Jun 30 23:59:59", 0, "2026-06-30T23:59:59", NO, 15),
    read("Jul 31 23:59:59", 0, "2026-07-31T23:59:59", NO, 15),
    read("Aug 31 23:59:59", 0, "2026-08-31T23:59:59", NO, 15),
    read("Sep 30 23:59:59", 0, "2026-09-30T23:59:59", NO, 15),
    read("Oct 31 23:59:59", 0, "2026-10-31T23:59:59", NO, 15),
    read("Nov 30 23:59:59", 0, "2026-11-30T23:59:59", NO, 15),
    read("Dec 31 23:59:59", 0, "2026-12-31T23:59:59", NO, 15),
    // Second 60 is the second after 59.
    read("Mar 14 09:15:60", 0, "2026-03-14T09:16:00", NO, 15),
    read("Dec 31 23:59:60", 0, "2027-01-01T00:00:00", NO, 15),
    refused("Mar 14 09:15:61", 0),
    // A place that is not 0, and the very end of the line.
    read("<34>Mar 14 09:15:02 demo-host", 4, "2026-03-14T09:15:02", NO, 15),
    read("at Mar 14 09:15:02", 3, "2026-03-14T09:15:02", NO, 15),
    refused("at Mar 14 09:15:02", 2),
    // What comes after is not read. The family has no fraction.
    read("Mar 14 09:15:02.123 demo-host", 0, "2026-03-14T09:15:02", NO, 15),
    // 29 February is read, and it is no time in 2026.
    no_time("Feb 29 12:00:00", 0),
    // What is refused.
    refused("mar 14 09:15:02", 0),
    refused("MAR 14 09:15:02", 0),
    refused("Mrz 14 09:15:02", 0),
    refused("Mar 1x 09:15:02", 0),
    refused("Mar 14 09:15:0x", 0),
    refused("Mar 14 09:15:021", 0),
    refused("Mar 00 09:15:02", 0),
    refused("Mar  0 09:15:02", 0),
    refused("Mar 32 09:15:02", 0),
    refused("Feb 30 12:00:00", 0),
    refused("Apr 31 12:00:00", 0),
    refused("Mar 14 24:00:00", 0),
    refused("Mar 14 09:60:00", 0),
    refused("Mar 14 09:15", 0),
    refused("", 0),
    refused("Mar 14 09:15:02", 1),
    refused("Mar 14 09:15:02", 15),
    refused("Mar 14 09:15:02", 16),
    refused("Mar14 09:15:02 x", 0),
    refused("Mar 4 09:15:02 x", 0),
    refused("Mar 14  09:15:02", 0),
    refused("Mar\t14 09:15:02", 0),
];

#[rustfmt::skip]
const SYSLOG_2024: &[Case] = &[
    read("Feb 29 12:00:00", 0, "2024-02-29T12:00:00", NO, 15),
    read("Mar  1 00:00:00", 0, "2024-03-01T00:00:00", NO, 15),
];

const SYSLOG_1989: &[Case] = &[no_time("Dec 31 23:59:59", 0)];

const SYSLOG_1990: &[Case] = &[read("Jan  1 00:00:00", 0, "1990-01-01T00:00:00", NO, 15)];

#[rustfmt::skip]
const SYSLOG_2100: &[Case] = &[
    read("Dec 31 23:59:59", 0, "2100-12-31T23:59:59", NO, 15),
    no_time("Feb 29 12:00:00", 0),
];

const SYSLOG_2101: &[Case] = &[no_time("Jan  1 00:00:00", 0)];

#[test]
fn syslog_reads_its_forms() {
    check(Family::Syslog, 2026, SYSLOG_2026);
}

#[test]
fn syslog_takes_its_year_from_the_caller() {
    check(Family::Syslog, 2024, SYSLOG_2024);
    check(Family::Syslog, 1989, SYSLOG_1989);
    check(Family::Syslog, 1990, SYSLOG_1990);
    check(Family::Syslog, 2100, SYSLOG_2100);
    check(Family::Syslog, 2101, SYSLOG_2101);
}

#[test]
fn syslog_says_the_month_and_the_day() {
    let timestamp = parse_timestamp(Family::Syslog, b"Mar  4 09:15:02", 0).unwrap();
    let When::NoYear(parts) = timestamp.when else {
        panic!("a syslog timestamp has no year");
    };
    assert_eq!((parts.month(), parts.day()), (3, 4));
}

// --------------------------------------------------------------------- access

#[rustfmt::skip]
const ACCESS: &[Case] = &[
    // The form of the table, and the first timestamp of testdata/access.log.
    read("14/Mar/2026:09:15:02 +0200", 0, "2026-03-14T07:15:02Z", off(120), 26),
    read(
        r#"203.0.113.7 - - [14/Mar/2026:09:15:02 +0200] "GET / HTTP/1.1" 200 8214"#,
        17,
        "2026-03-14T07:15:02Z",
        off(120),
        26,
    ),
    read("14/Mar/2026:09:15:02 -0500", 0, "2026-03-14T14:15:02Z", off(-300), 26),
    read("14/Mar/2026:09:15:02 +0000", 0, "2026-03-14T09:15:02Z", off(0), 26),
    read("14/Mar/2026:09:15:02 -0000", 0, "2026-03-14T09:15:02Z", off(0), 26),
    read("14/Mar/2026:09:15:02 +0530", 0, "2026-03-14T03:45:02Z", off(330), 26),
    // Every month.
    read("01/Jan/2026:00:00:00 +0000", 0, "2026-01-01T00:00:00Z", off(0), 26),
    read("28/Feb/2026:23:59:59 +0000", 0, "2026-02-28T23:59:59Z", off(0), 26),
    read("31/Mar/2026:23:59:59 +0000", 0, "2026-03-31T23:59:59Z", off(0), 26),
    read("30/Apr/2026:23:59:59 +0000", 0, "2026-04-30T23:59:59Z", off(0), 26),
    read("31/May/2026:23:59:59 +0000", 0, "2026-05-31T23:59:59Z", off(0), 26),
    read("30/Jun/2026:23:59:59 +0000", 0, "2026-06-30T23:59:59Z", off(0), 26),
    read("31/Jul/2026:23:59:59 +0000", 0, "2026-07-31T23:59:59Z", off(0), 26),
    read("31/Aug/2026:23:59:59 +0000", 0, "2026-08-31T23:59:59Z", off(0), 26),
    read("30/Sep/2026:23:59:59 +0000", 0, "2026-09-30T23:59:59Z", off(0), 26),
    read("31/Oct/2026:23:59:59 +0000", 0, "2026-10-31T23:59:59Z", off(0), 26),
    read("30/Nov/2026:23:59:59 +0000", 0, "2026-11-30T23:59:59Z", off(0), 26),
    read("31/Dec/2026:23:59:59 +0000", 0, "2026-12-31T23:59:59Z", off(0), 26),
    // A zone moves the time over midnight, over the end of a month and over New Year.
    read("14/Mar/2026:00:30:00 +0200", 0, "2026-03-13T22:30:00Z", off(120), 26),
    read("01/Mar/2026:00:30:00 +0200", 0, "2026-02-28T22:30:00Z", off(120), 26),
    read("01/Jan/2026:00:30:00 +0200", 0, "2025-12-31T22:30:00Z", off(120), 26),
    read("31/Dec/2025:23:30:00 -0100", 0, "2026-01-01T00:30:00Z", off(-60), 26),
    // Second 60 is the second after 59.
    read("31/Dec/2026:23:59:60 +0000", 0, "2027-01-01T00:00:00Z", off(0), 26),
    refused("14/Mar/2026:09:15:61 +0200", 0),
    // The edges of the valid years.
    refused("31/Dec/1989:23:59:59 +0000", 0),
    read("01/Jan/1990:00:00:00 +0000", 0, "1990-01-01T00:00:00Z", off(0), 26),
    read("31/Dec/2100:23:59:59 +0000", 0, "2100-12-31T23:59:59Z", off(0), 26),
    refused("01/Jan/2101:00:00:00 +0000", 0),
    // Days that exist and days that do not.
    read("29/Feb/2024:12:00:00 +0000", 0, "2024-02-29T12:00:00Z", off(0), 26),
    refused("29/Feb/2026:12:00:00 +0000", 0),
    refused("31/Apr/2026:12:00:00 +0000", 0),
    // An offset of 18 hours is the last one.
    read("14/Mar/2026:09:15:02 +1800", 0, "2026-03-13T15:15:02Z", off(1080), 26),
    read("14/Mar/2026:09:15:02 -1800", 0, "2026-03-15T03:15:02Z", off(-1080), 26),
    refused("14/Mar/2026:09:15:02 +1801", 0),
    refused("14/Mar/2026:09:15:02 +1900", 0),
    refused("14/Mar/2026:09:15:02 +0260", 0),
    // A place that is not 0, and the very end of the line.
    read("[14/Mar/2026:09:15:02 +0200", 1, "2026-03-14T07:15:02Z", off(120), 26),
    refused("[14/Mar/2026:09:15:02 +0200", 0),
    // The zone is required, in its one form.
    refused("14/Mar/2026:09:15:02", 0),
    refused(r#"14/Mar/2026:09:15:02 "GET / HTTP/1.1" 200"#, 0),
    refused("14/Mar/2026:09:15:02 +02:00", 0),
    refused("14/Mar/2026:09:15:02 +02001", 0),
    refused("14/Mar/2026:09:15:02 +020", 0),
    refused("14/Mar/2026:09:15:02 +020 x", 0),
    refused("14/Mar/2026:09:15:02 0200 x", 0),
    refused("14/Mar/2026:09:15:02  +0200", 0),
    refused("14/Mar/2026:09:15:02+0200 x", 0),
    refused("14/Mar/2026:09:15:02 Z     ", 0),
    // What else is refused.
    refused("14/mar/2026:09:15:02 +0200", 0),
    refused("14/MAR/2026:09:15:02 +0200", 0),
    refused("14/Mrz/2026:09:15:02 +0200", 0),
    refused("1x/Mar/2026:09:15:02 +0200", 0),
    refused("14/Mar/2o26:09:15:02 +0200", 0),
    refused("14/Mar/2026:09:15:0x +0200", 0),
    refused("00/Mar/2026:09:15:02 +0200", 0),
    refused("32/Mar/2026:09:15:02 +0200", 0),
    refused("14/Mar/2026:24:00:00 +0200", 0),
    refused("14/Mar/2026:09:60:00 +0200", 0),
    refused("14/Mar/2026 09:15:02 +0200", 0),
    refused("14-Mar-2026:09:15:02 +0200", 0),
    refused("4/Mar/2026:09:15:02 +0200 x", 0),
    refused("14/Mar/2026:09:15", 0),
    refused("", 0),
    refused("14/Mar/2026:09:15:02 +0200", 1),
    refused("14/Mar/2026:09:15:02 +0200", 26),
    refused("14/Mar/2026:09:15:02 +0200", 27),
];

#[test]
fn access_reads_its_form() {
    check(Family::Access, 2026, ACCESS);
}

// ---------------------------------------------------------------------- epoch

#[rustfmt::skip]
const EPOCH: &[Case] = &[
    // Every form of the table, and the first timestamp of testdata/epoch.log and of
    // testdata/epoch-seconds.log.
    read("1773479705", 0, "2026-03-14T09:15:05Z", UTC, 10),
    read("1773479705.5", 0, "2026-03-14T09:15:05.500Z", UTC, 12),
    read("1773479705.640", 0, "2026-03-14T09:15:05.640Z", UTC, 14),
    read("1773479705.640123", 0, "2026-03-14T09:15:05.640123Z", UTC, 17),
    read("1773479705640", 0, "2026-03-14T09:15:05.640Z", UTC, 13),
    read(
        r#"1773479705640 level=info msg="Starting thumbnail worker 0.9.3""#,
        0,
        "2026-03-14T09:15:05.640Z",
        UTC,
        13,
    ),
    read(
        "1773479702.250 main Started 2 workers on the queue reports at queue.example.com",
        0,
        "2026-03-14T09:15:02.250Z",
        UTC,
        14,
    ),
    // 10 and 13 digits are read. 9, 11, 12 and 14 are refused.
    refused("177347970", 0),
    refused("17734797056", 0),
    refused("177347970564", 0),
    refused("17734797056401", 0),
    refused("177347970 level=info", 0),
    refused("17734797056 level=info", 0),
    refused("177347970564 level=info", 0),
    // A digit before or after refuses it.
    read("x1773479705 started", 1, "2026-03-14T09:15:05Z", UTC, 10),
    refused("51773479705 started", 1),
    read("x1773479705640 started", 1, "2026-03-14T09:15:05.640Z", UTC, 13),
    refused("51773479705640 started", 1),
    refused("1773479705640 started", 3),
    // The fraction is cut after six digits and never rounded. It comes after `.` only.
    read("1773479705.123456789", 0, "2026-03-14T09:15:05.123456Z", UTC, 20),
    read("1773479705.9999999", 0, "2026-03-14T09:15:05.999999Z", UTC, 18),
    refused("1773479705.1234567890", 0),
    read("1773479705. Done", 0, "2026-03-14T09:15:05Z", UTC, 10),
    read("1773479705,640", 0, "2026-03-14T09:15:05Z", UTC, 10),
    // Milliseconds have no fraction. What comes after them is not read.
    read("1773479705640.5", 0, "2026-03-14T09:15:05.640Z", UTC, 13),
    // The edges of the valid years: 1990-01-01 is second 631,152,000 and 2101-01-01 is
    // second 4,133,980,800.
    refused("0631151999", 0),
    read("0631152000", 0, "1990-01-01T00:00:00Z", UTC, 10),
    read("4133980799.999999", 0, "2100-12-31T23:59:59.999999Z", UTC, 17),
    refused("4133980800", 0),
    refused("0631151999999", 0),
    read("0631152000000", 0, "1990-01-01T00:00:00Z", UTC, 13),
    read("4133980799999", 0, "2100-12-31T23:59:59.999Z", UTC, 13),
    refused("4133980800000", 0),
    refused("9999999999", 0),
    refused("9999999999999", 0),
    // A place that is not 0, and the very end of the line.
    read("ts=1773479705", 3, "2026-03-14T09:15:05Z", UTC, 10),
    read("ts=1773479705640", 3, "2026-03-14T09:15:05.640Z", UTC, 13),
    read("[1773479705.640] started", 1, "2026-03-14T09:15:05.640Z", UTC, 14),
    // What is refused.
    refused("17734797o5", 0),
    refused("17734797", 0),
    refused("-1773479705", 0),
    refused(" 1773479705", 0),
    refused("", 0),
    refused("1773479705", 10),
    refused("1773479705", 11),
];

#[test]
fn epoch_reads_its_forms() {
    check(Family::Epoch, 2026, EPOCH);
}

// ------------------------------------------------------------- every family

#[test]
fn a_family_has_its_name() {
    let names: Vec<&str> = Family::ALL.iter().map(|family| family.name()).collect();
    assert_eq!(names, ["iso8601", "datetime", "syslog", "access", "epoch"]);
}

/// A number from a counter. The same counter always gives the same number.
fn mix(counter: u64) -> u64 {
    let mut x = counter.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A byte for a line of the test: mostly one that a timestamp could hold, sometimes any.
fn any_byte(counter: u64) -> u8 {
    const LIKELY: &[u8] = b"0123456789 :-/.,+TtZz[]JanFebMarDec";
    let number = mix(counter);
    if number.is_multiple_of(4) {
        (number >> 8) as u8
    } else {
        LIKELY[(number >> 8) as usize % LIKELY.len()]
    }
}

/// Line `n` of the test: a timestamp at an edge of what a parser reads, after a few bytes
/// of anything, with a few bytes changed, sometimes cut short, and with a tail of anything.
fn line_of_bytes(n: u64) -> Vec<u8> {
    const SEEDS: &[&str] = &[
        "2026-03-14T09:15:02.123456789+02:00",
        "2100-12-31T23:59:60.999999999-18:00",
        "1990-01-01t00:00:00,5Z",
        "2026-03-14 09:15:02.123456789 +02:00",
        "1990/01/01 00:00:00 +1800",
        "2024-02-29 23:59:60,999999 z",
        "Mar 14 09:15:02",
        "Feb 29 23:59:60",
        "Dec  1 00:00:00",
        "14/Mar/2026:09:15:02 +0200",
        "31/Dec/2100:23:59:60 -1800",
        "1773479705.123456789",
        "4133980799.999999999",
        "1773479705640",
        "9999999999999",
        "",
    ];
    let pick = |slot: u64| mix(n * 1_000 + slot);

    let mut line = Vec::new();
    for i in 0..pick(0) % 9 {
        line.push(any_byte(n * 1_000 + 100 + i));
    }
    line.extend_from_slice(SEEDS[pick(1) as usize % SEEDS.len()].as_bytes());
    if !line.is_empty() {
        for i in 0..pick(2) % 4 {
            let place = pick(10 + i) as usize % line.len();
            line[place] = any_byte(n * 1_000 + 200 + i);
        }
    }
    if pick(3).is_multiple_of(4) {
        line.truncate(pick(4) as usize % (line.len() + 1));
    }
    for i in 0..pick(5) % 40 {
        line.push(any_byte(n * 1_000 + 300 + i));
    }
    line
}

#[test]
fn no_parser_panics_on_any_bytes() {
    let mut read = 0;
    for n in 0..400 {
        let line = line_of_bytes(n);
        for family in Family::ALL {
            for at in (0..=80).chain([usize::MAX - 1, usize::MAX]) {
                let Some(timestamp) = parse_timestamp(family, &line, at) else {
                    continue;
                };
                read += 1;
                assert!(
                    timestamp.len > 0 && timestamp.len <= line.len() - at,
                    "{} used {} bytes at {at} of {line:?}",
                    family.name(),
                    timestamp.len
                );
                // Writing back and giving a year must not panic either.
                match timestamp.when {
                    When::Time(time) => drop(time.to_iso(true)),
                    When::NoYear(parts) => {
                        for year in [i32::MIN, 1989, 1990, 2024, 2026, 2100, 2101, i32::MAX] {
                            drop(parts.in_year(year).map(|time| time.to_iso(false)));
                        }
                    }
                }
            }
        }
    }
    // The lines are not all noise: about one in four still holds a timestamp.
    assert!(read > 50, "only {read} timestamps were read");
}
