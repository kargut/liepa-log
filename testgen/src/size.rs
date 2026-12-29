//! The size of a file as a person writes it: `1000`, `64KB`, `512mb`, `1GB`.

use std::fmt;

/// The error for a text that is not a size. Its message shows the accepted
/// form and leaves the text to the caller, who has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeError(());

impl fmt::Display for SizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "a size is a whole number above 0, in bytes or with KB, MB or GB, \
             such as 1048576, 64KB, 512MB or 1GB",
        )
    }
}

impl std::error::Error for SizeError {}

/// Parses a size into a number of bytes.
///
/// A size is a whole number above 0, alone or followed by `KB`, `MB` or `GB`
/// in upper or lower case. The units are powers of 1,024.
pub fn parse_size(text: &str) -> Result<u64, SizeError> {
    let refused = || SizeError(());
    let digits_end = text
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, unit) = text.split_at(digits_end);
    let factor: u64 = match unit.to_ascii_uppercase().as_str() {
        "" => 1,
        "KB" => 1 << 10,
        "MB" => 1 << 20,
        "GB" => 1 << 30,
        _ => return Err(refused()),
    };
    // An empty number and one too large for 64 bits both fail here.
    let number: u64 = digits.parse().map_err(|_| refused())?;
    if number == 0 {
        return Err(refused());
    }
    number.checked_mul(factor).ok_or_else(refused)
}
