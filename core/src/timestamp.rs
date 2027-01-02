//! The five families of timestamps, with one parser for each.
//!
//! A parser gets the bytes of a line and a place to start. It says what time is written
//! there and how many bytes it used, or nothing. It reads the digits by hand: no regular
//! expression, no `str::parse`, no allocation. It never panics, and it reads no byte
//! outside the line.

use serde::Serialize;

use crate::time::{MICROS_PER_MINUTE, MICROS_PER_SECOND, Time, days_in_month};

/// A family of timestamp formats. Each family has one parser. As JSON it is its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    /// `2026-03-14T09:15:02`, with an optional fraction and an optional zone.
    Iso8601,
    /// `2026-03-14 09:15:02` or `2026/03/14 09:15:02`, with an optional fraction and an
    /// optional zone.
    Datetime,
    /// `Mar 14 09:15:02` or `Mar  4 09:15:02`. It has no year and no zone.
    Syslog,
    /// `14/Mar/2026:09:15:02 +0200`, the form of web server logs. The zone is required.
    Access,
    /// 10 digits of seconds since 1970 with an optional fraction, or 13 digits of
    /// milliseconds. Always UTC.
    Epoch,
}

impl Family {
    /// The five families, in the order in which a tie between them is settled.
    pub const ALL: [Family; 5] = [
        Family::Iso8601,
        Family::Datetime,
        Family::Syslog,
        Family::Access,
        Family::Epoch,
    ];

    /// The name of the family as text: `iso8601`, `datetime`, `syslog`, `access` or `epoch`.
    pub const fn name(self) -> &'static str {
        match self {
            Family::Iso8601 => "iso8601",
            Family::Datetime => "datetime",
            Family::Syslog => "syslog",
            Family::Access => "access",
            Family::Epoch => "epoch",
        }
    }
}

/// The zone of a timestamp, as it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    /// No zone was written. The time is taken as written.
    None,
    /// `Z` or `z` was written, or the family is always UTC.
    Utc,
    /// An offset was written, in minutes east of UTC: `+02:00` is 120 and `-0500` is -300.
    /// It is never more than 18 hours.
    Offset(i16),
}

/// A timestamp that a parser read in a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    /// The time, or what a timestamp without a year says of it.
    pub when: When,
    /// The zone as written. When there is one, the time is already in UTC.
    pub zone: Zone,
    /// The number of bytes the timestamp takes in the line, from the place where it starts.
    pub len: usize,
}

/// What a timestamp says about the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// A time. Every family but `syslog` gives one.
    Time(Time),
    /// A month, a day and a time of day. The `syslog` family has no year.
    NoYear(NoYear),
}

/// The month, the day and the time of day of a timestamp that has no year.
///
/// The day exists in that month in a leap year. Whether it exists in a given year is
/// answered by [`NoYear::in_year`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoYear {
    month: u32,
    day: u32,
    micros_of_day: i64,
}

impl NoYear {
    /// The month, from 1 to 12.
    pub const fn month(self) -> u32 {
        self.month
    }

    /// The day of the month, from 1 to 31.
    pub const fn day(self) -> u32 {
        self.day
    }

    /// The time in the given year, taken as written.
    ///
    /// Returns nothing when the day does not exist in that year, as 29 February in 2026, or
    /// when the year is outside 1990 to 2100.
    pub fn in_year(self, year: i32) -> Option<Time> {
        Time::from_date(year, self.month, self.day, self.micros_of_day)
    }
}

/// Reads a timestamp of the given family that starts at byte `at` of `line`.
///
/// Returns the time, the zone as written and the bytes used, or nothing when the bytes
/// there are not a timestamp of that family. What comes after the timestamp is not looked
/// at, except that a number of the timestamp must not go on. Never panics, whatever the
/// bytes are and wherever `at` is, and reads no byte outside `line`.
pub fn parse_timestamp(family: Family, line: &[u8], at: usize) -> Option<Timestamp> {
    match family {
        Family::Iso8601 => iso8601(line, at),
        Family::Datetime => datetime(line, at),
        Family::Syslog => syslog(line, at),
        Family::Access => access(line, at),
        Family::Epoch => epoch(line, at),
    }
}

// --------------------------------------------------------------- the parsers

/// `2026-03-14T09:15:02.123456+02:00`: `T` or `t`, then an optional fraction, then an
/// optional zone right after it.
fn iso8601(line: &[u8], at: usize) -> Option<Timestamp> {
    let rest = line.get(at..)?;
    let t: &[u8; 19] = rest.first_chunk()?;
    if t[4] != b'-' || t[7] != b'-' || !matches!(t[10], b'T' | b't') {
        return None;
    }
    let year = four_digits(t[0], t[1], t[2], t[3])?;
    let month = two_digits(t[5], t[6])?;
    let day = two_digits(t[8], t[9])?;
    let seconds = clock(&t[11..])?;

    let (micros, fraction_len) = fraction(&rest[19..], true)?;
    let (zone, zone_len) = zone(&rest[19 + fraction_len..]);

    let written = Time::from_date(year, month, day, seconds * MICROS_PER_SECOND + micros)?;
    Some(Timestamp {
        when: When::Time(to_utc(written, zone)),
        zone,
        len: 19 + fraction_len + zone_len,
    })
}

/// `2026-03-14 09:15:02.123456 +02:00`: `-` or `/` in the date, then an optional fraction,
/// then an optional zone after no space or one.
fn datetime(line: &[u8], at: usize) -> Option<Timestamp> {
    let rest = line.get(at..)?;
    let t: &[u8; 19] = rest.first_chunk()?;
    if !matches!(t[4], b'-' | b'/') || t[7] != t[4] || t[10] != b' ' {
        return None;
    }
    let year = four_digits(t[0], t[1], t[2], t[3])?;
    let month = two_digits(t[5], t[6])?;
    let day = two_digits(t[8], t[9])?;
    let seconds = clock(&t[11..])?;

    let (micros, fraction_len) = fraction(&rest[19..], true)?;
    let mut len = 19 + fraction_len;

    // The space belongs to the timestamp only when a zone comes after it.
    let space = usize::from(rest.get(len) == Some(&b' '));
    let (zone, zone_len) = zone(&rest[len + space..]);
    if zone_len > 0 {
        len += space + zone_len;
    }

    let written = Time::from_date(year, month, day, seconds * MICROS_PER_SECOND + micros)?;
    Some(Timestamp {
        when: When::Time(to_utc(written, zone)),
        zone,
        len,
    })
}

/// `Mar 14 09:15:02`: an English month name, then a day of two digits or of a space and one
/// digit. There is no year, so the result is not a time yet.
fn syslog(line: &[u8], at: usize) -> Option<Timestamp> {
    let rest = line.get(at..)?;
    let t: &[u8; 15] = rest.first_chunk()?;
    if t[3] != b' ' || t[6] != b' ' {
        return None;
    }
    let month = month_name(t[0], t[1], t[2])?;
    let day = if t[4] == b' ' {
        two_digits(b'0', t[5])?
    } else {
        two_digits(t[4], t[5])?
    };
    // 2024 is a leap year: 29 February is a day until the year says it is not.
    if day < 1 || day > days_in_month(2024, month) {
        return None;
    }
    let seconds = clock(&t[7..])?;
    if rest.get(15).is_some_and(u8::is_ascii_digit) {
        return None;
    }

    Some(Timestamp {
        when: When::NoYear(NoYear {
            month,
            day,
            micros_of_day: seconds * MICROS_PER_SECOND,
        }),
        zone: Zone::None,
        len: 15,
    })
}

/// `14/Mar/2026:09:15:02 +0200`: always 26 bytes, with one space before a zone of a sign
/// and four digits.
fn access(line: &[u8], at: usize) -> Option<Timestamp> {
    let rest = line.get(at..)?;
    let t: &[u8; 26] = rest.first_chunk()?;
    if t[2] != b'/' || t[6] != b'/' || t[11] != b':' || t[20] != b' ' {
        return None;
    }
    let day = two_digits(t[0], t[1])?;
    let month = month_name(t[3], t[4], t[5])?;
    let year = four_digits(t[7], t[8], t[9], t[10])?;
    let seconds = clock(&t[12..20])?;

    // The zone is required, and only `+0200` is its form here.
    let (zone, zone_len) = zone(&rest[21..]);
    if zone_len != 5 {
        return None;
    }

    let written = Time::from_date(year, month, day, seconds * MICROS_PER_SECOND)?;
    Some(Timestamp {
        when: When::Time(to_utc(written, zone)),
        zone,
        len: 26,
    })
}

/// `1773479705`, `1773479705.640` or `1773479705640`: 10 digits of seconds with an optional
/// fraction after `.`, or 13 digits of milliseconds. No digit comes before or after.
fn epoch(line: &[u8], at: usize) -> Option<Timestamp> {
    let rest = line.get(at..)?;
    if at > 0 && line[at - 1].is_ascii_digit() {
        return None;
    }
    let digits = count_digits(rest, 14);
    let mut number: i64 = 0;
    for &byte in &rest[..digits] {
        number = number * 10 + i64::from(byte - b'0');
    }

    let (micros, len) = match digits {
        10 => {
            let (micros, fraction_len) = fraction(&rest[10..], false)?;
            (number * MICROS_PER_SECOND + micros, 10 + fraction_len)
        }
        13 => (number * 1_000, 13),
        _ => return None,
    };

    Some(Timestamp {
        when: When::Time(Time::from_epoch_micros(micros)?),
        zone: Zone::Utc,
        len,
    })
}

// ------------------------------------------------- the pieces they are made of

/// The number written in two digits, or nothing when a byte is not a digit.
#[inline]
pub(crate) fn two_digits(tens: u8, ones: u8) -> Option<u32> {
    // A byte that is not a digit gives a value above 9.
    let tens = tens.wrapping_sub(b'0');
    let ones = ones.wrapping_sub(b'0');
    if tens > 9 || ones > 9 {
        return None;
    }
    Some(u32::from(tens) * 10 + u32::from(ones))
}

/// The year written in four digits, or nothing when a byte is not a digit.
#[inline]
pub(crate) fn four_digits(a: u8, b: u8, c: u8, d: u8) -> Option<i32> {
    let year = two_digits(a, b)? * 100 + two_digits(c, d)?;
    Some(year as i32)
}

/// The number of digits at the start of `bytes`, counted up to `most`.
#[inline]
fn count_digits(bytes: &[u8], most: usize) -> usize {
    bytes
        .iter()
        .take(most)
        .take_while(|byte| byte.is_ascii_digit())
        .count()
}

/// The seconds since midnight of `09:15:02` at the start of `bytes`.
///
/// The hour is 00 to 23 and the minute 00 to 59. Second 60 is read as the second after 59.
#[inline]
fn clock(bytes: &[u8]) -> Option<i64> {
    let t: &[u8; 8] = bytes.first_chunk()?;
    if t[2] != b':' || t[5] != b':' {
        return None;
    }
    let hour = two_digits(t[0], t[1])?;
    let minute = two_digits(t[3], t[4])?;
    let second = two_digits(t[6], t[7])?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(i64::from(hour * 3_600 + minute * 60 + second))
}

/// The number of an English month name with a capital first letter, `Jan` to `Dec`.
#[inline]
fn month_name(a: u8, b: u8, c: u8) -> Option<u32> {
    Some(match &[a, b, c] {
        b"Jan" => 1,
        b"Feb" => 2,
        b"Mar" => 3,
        b"Apr" => 4,
        b"May" => 5,
        b"Jun" => 6,
        b"Jul" => 7,
        b"Aug" => 8,
        b"Sep" => 9,
        b"Oct" => 10,
        b"Nov" => 11,
        b"Dec" => 12,
        _ => return None,
    })
}

/// What comes right after the seconds: a fraction or none. `after` starts there.
///
/// Returns the microseconds of the fraction and the bytes it takes, both 0 when there is
/// none. A fraction is `.`, or `,` where `comma` allows it, and 1 to 9 digits. Digits after
/// the sixth are cut, not rounded: a time is never moved forward.
///
/// Returns nothing when a number goes on where it must end: a digit right after the
/// seconds, or a tenth digit in the fraction.
#[inline]
pub(crate) fn fraction(after: &[u8], comma: bool) -> Option<(i64, usize)> {
    match after.first() {
        Some(byte) if byte.is_ascii_digit() => return None,
        Some(b'.') => {}
        Some(b',') if comma => {}
        _ => return Some((0, 0)),
    }
    let digits = count_digits(&after[1..], 10);
    if digits == 0 {
        // A full stop or a comma that ends a sentence, not a fraction.
        return Some((0, 0));
    }
    if digits == 10 {
        return None;
    }
    let mut micros: i64 = 0;
    for place in 0..6 {
        let digit = if place < digits {
            after[1 + place] - b'0'
        } else {
            0
        };
        micros = micros * 10 + i64::from(digit);
    }
    Some((micros, 1 + digits))
}

/// The zone at the start of `after`, and the bytes it takes. No zone takes 0 bytes.
///
/// A zone is `Z` or `z` with no letter or digit after it, or a sign with `02`, `0200` or
/// `02:00`. The minutes are 00 to 59, and the offset is 18 hours at most. Anything else is
/// not a zone: three digits, five digits, or `+19:00`.
#[inline]
pub(crate) fn zone(after: &[u8]) -> (Zone, usize) {
    const NO_ZONE: (Zone, usize) = (Zone::None, 0);

    let east = match after.first() {
        Some(b'Z' | b'z') => {
            // `Zone` or `zip` after a space is a word, not a zone.
            return if after.get(1).is_some_and(u8::is_ascii_alphanumeric) {
                NO_ZONE
            } else {
                (Zone::Utc, 1)
            };
        }
        Some(b'+') => true,
        Some(b'-') => false,
        _ => return NO_ZONE,
    };

    let (hours, minutes, len) = match count_digits(&after[1..], 5) {
        4 => (
            two_digits(after[1], after[2]),
            two_digits(after[3], after[4]),
            5,
        ),
        2 => {
            let hours = two_digits(after[1], after[2]);
            // `:` and two digits are the minutes, unless the digits go on or are over 59.
            let minutes = match after.get(3..6) {
                Some(&[b':', tens, ones]) if !after.get(6).is_some_and(u8::is_ascii_digit) => {
                    two_digits(tens, ones).filter(|&minutes| minutes <= 59)
                }
                _ => None,
            };
            match minutes {
                Some(minutes) => (hours, Some(minutes), 6),
                None => (hours, Some(0), 3),
            }
        }
        _ => return NO_ZONE,
    };
    let (Some(hours), Some(minutes)) = (hours, minutes) else {
        return NO_ZONE;
    };

    let offset = hours * 60 + minutes;
    if minutes > 59 || offset > 18 * 60 {
        return NO_ZONE;
    }
    // At most 1,080, so it fits.
    let offset = offset as i16;
    (Zone::Offset(if east { offset } else { -offset }), len)
}

/// The UTC time of a time that was written in a zone.
///
/// A place east of UTC is ahead of it, so its offset is taken away.
#[inline]
pub(crate) fn to_utc(written: Time, zone: Zone) -> Time {
    match zone {
        Zone::Offset(minutes) => Time(written.0 - i64::from(minutes) * MICROS_PER_MINUTE),
        Zone::None | Zone::Utc => written,
    }
}
