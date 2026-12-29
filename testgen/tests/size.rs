//! Tests of the size parser.

use liepa_log_testgen::parse_size;

#[test]
fn a_number_alone_is_bytes() {
    assert_eq!(parse_size("1000"), Ok(1_000));
    assert_eq!(parse_size("1"), Ok(1));
}

#[test]
fn the_units_are_powers_of_1024() {
    assert_eq!(parse_size("64KB"), Ok(64 * 1_024));
    assert_eq!(parse_size("512mb"), Ok(512 * 1_024 * 1_024));
    assert_eq!(parse_size("1GB"), Ok(1_024 * 1_024 * 1_024));
}

#[test]
fn the_units_are_read_in_upper_and_lower_case() {
    for text in ["2KB", "2kb", "2Kb", "2kB"] {
        assert_eq!(parse_size(text), Ok(2_048), "{text}");
    }
}

#[test]
fn every_other_form_is_refused_with_the_accepted_form() {
    let refused = [
        "",
        "0",
        "0KB",
        "-5",
        "+5",
        "1.5MB",
        "1,5MB",
        "MB",
        "10TB",
        "10B",
        "1 GB",
        " 1GB",
        "1GB ",
        "0x10",
        // Too large for 64 bits, alone and with its unit.
        "99999999999999999999",
        "17179869184GB",
    ];
    for text in refused {
        let error = parse_size(text).expect_err(text);
        let message = error.to_string();
        for form in ["KB", "MB", "GB", "1048576", "64KB"] {
            assert!(message.contains(form), "'{text}': {message}");
        }
    }
}

#[test]
fn the_largest_size_that_fits_is_read() {
    assert_eq!(parse_size("18446744073709551615"), Ok(u64::MAX));
    assert_eq!(parse_size("17179869183GB"), Ok(17_179_869_183 << 30));
}
