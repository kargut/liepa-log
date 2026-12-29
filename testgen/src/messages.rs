//! The messages of ordinary records and the lines of stack traces.
//!
//! A template is text with fields in braces. Each field takes its numbers
//! from the random generator, in the order the fields stand in the template.
//! No template holds the words of a planted repeat or the planted token.

use crate::rng::SplitMix64;

pub(crate) const INFO: [&str; 10] = [
    "request {hex} completed in {ms} ms status=200",
    "accepted connection from {ip} port={port}",
    "user u-{n} signed in from {ip}",
    "order ord-{hex} created items={small} total_cents={n}",
    "job job-{n} finished in {ms} ms rows={n}",
    "session s-{hex} closed after {ms} ms",
    "sent {n} bytes to {ip} for request {hex}",
    "batch {n} flushed records={n} to db-{small}.example.com",
    "queue depth {n} consumers={small}",
    "uploaded report rpt-{hex} size={n} KB to files.example.com",
];

pub(crate) const DEBUG: [&str; 6] = [
    "lookup key=k-{hex} hit=true took {ms} ms",
    "pool db-{small}.example.com in_use={small} idle={small}",
    "parsed {n} bytes of request {hex}",
    "retry budget for {ip} is {small}",
    "lock l-{n} held for {ms} ms",
    "resolved api-{small}.example.com to {ip}",
];

pub(crate) const WARN: [&str; 5] = [
    "slow query q-{hex} took {ms} ms rows={n}",
    "retrying request {hex} to {ip} attempt={small}",
    "rate limit near for client {ip}: {n} requests in window",
    "disk usage at {pct}% on vol-{small}",
    "response from api-{small}.example.com took {ms} ms",
];

pub(crate) const ERROR: [&str; 5] = [
    "request {hex} failed status=500 after {ms} ms",
    "connection to {ip} port={port} refused",
    "job job-{n} failed: input row {n} is invalid",
    "write to db-{small}.example.com failed after {ms} ms",
    "payment pay-{hex} rejected by gateway.example.com code=E{n}",
];

/// The first three bytes of the address ranges reserved for examples.
const NETWORKS: [&str; 3] = ["192.0.2.", "198.51.100.", "203.0.113."];

/// The invented classes of stack traces: the package and the class.
const CLASSES: [(&str, &str); 12] = [
    ("com.example.demo.orders", "OrderService"),
    ("com.example.demo.orders", "OrderValidator"),
    ("com.example.demo.payments", "PaymentGateway"),
    ("com.example.demo.payments", "LedgerWriter"),
    ("com.example.demo.http", "RequestRouter"),
    ("com.example.demo.http", "ResponseEncoder"),
    ("com.example.demo.store", "ConnectionPool"),
    ("com.example.demo.store", "RowMapper"),
    ("com.example.demo.jobs", "JobRunner"),
    ("com.example.demo.jobs", "BatchLoader"),
    ("com.example.demo.auth", "SessionStore"),
    ("com.example.demo.auth", "TokenChecker"),
];

const METHODS: [&str; 10] = [
    "handle", "process", "validate", "load", "store", "dispatch", "invoke", "run", "apply",
    "commit",
];

/// Appends a template with its fields filled in.
pub(crate) fn push_message(out: &mut Vec<u8>, template: &str, rng: &mut SplitMix64) {
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.extend_from_slice(&rest.as_bytes()[..open]);
        let close = open + rest[open..].find('}').expect("a field is closed");
        match &rest[open + 1..close] {
            "n" => push_number(out, 1 + rng.below(9_999)),
            "small" => push_number(out, 1 + rng.below(16)),
            "ms" => push_number(out, 1 + rng.below(2_500)),
            "pct" => push_number(out, 80 + rng.below(20)),
            "port" => push_number(out, 1_024 + rng.below(64_512)),
            "hex" => push_hex(out, rng.below(1 << 32)),
            "ip" => {
                out.extend_from_slice(NETWORKS[rng.below(3) as usize].as_bytes());
                push_number(out, 1 + rng.below(254));
            }
            field => unreachable!("the field {{{field}}} is not known"),
        }
        rest = &rest[close + 1..];
    }
    out.extend_from_slice(rest.as_bytes());
}

/// Appends one line of a stack trace, with its line end.
pub(crate) fn push_trace_line(out: &mut Vec<u8>, rng: &mut SplitMix64) {
    let (package, class) = CLASSES[rng.below(CLASSES.len() as u64) as usize];
    let method = METHODS[rng.below(METHODS.len() as u64) as usize];
    out.extend_from_slice(b"    at ");
    out.extend_from_slice(package.as_bytes());
    out.push(b'.');
    out.extend_from_slice(class.as_bytes());
    out.push(b'.');
    out.extend_from_slice(method.as_bytes());
    out.push(b'(');
    out.extend_from_slice(class.as_bytes());
    out.extend_from_slice(b".java:");
    push_number(out, 10 + rng.below(990));
    out.extend_from_slice(b")\n");
}

/// Appends a number in decimal.
pub(crate) fn push_number(out: &mut Vec<u8>, mut number: u64) {
    let mut digits = [0_u8; 20];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + (number % 10) as u8;
        number /= 10;
        if number == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[start..]);
}

/// Appends the low 32 bits of a number as eight hexadecimal digits.
fn push_hex(out: &mut Vec<u8>, number: u64) {
    for shift in (0..8).rev() {
        out.push(b"0123456789abcdef"[((number >> (shift * 4)) & 0xF) as usize]);
    }
}

#[cfg(test)]
mod tests {
    use super::{DEBUG, ERROR, INFO, WARN, push_message, push_number, push_trace_line};
    use crate::rng::SplitMix64;

    fn all_templates() -> Vec<&'static str> {
        [&INFO[..], &DEBUG[..], &WARN[..], &ERROR[..]].concat()
    }

    #[test]
    fn there_are_at_least_twenty_templates_and_no_two_are_equal() {
        let mut templates = all_templates();
        assert!(templates.len() >= 20);
        templates.sort_unstable();
        templates.dedup();
        assert_eq!(templates.len(), all_templates().len());
    }

    #[test]
    fn no_template_holds_a_planted_text() {
        for template in all_templates() {
            for planted in [
                "heartbeat",
                "cache refresh",
                "config reloaded",
                "DEMO-TIMEOUT-7F3A",
            ] {
                assert!(!template.contains(planted), "{template}");
            }
        }
    }

    #[test]
    fn every_template_fills_all_its_fields() {
        let mut rng = SplitMix64::new(1);
        for template in all_templates() {
            for _ in 0..50 {
                let mut out = Vec::new();
                push_message(&mut out, template, &mut rng);
                let message = String::from_utf8(out).expect("a message is ASCII");
                assert!(!message.contains(['{', '}', '\n', '\r']), "{message}");
            }
        }
    }

    #[test]
    fn a_trace_line_starts_with_four_spaces_and_at() {
        let mut rng = SplitMix64::new(1);
        let mut out = Vec::new();
        push_trace_line(&mut out, &mut rng);
        let line = String::from_utf8(out).expect("a trace line is ASCII");
        assert!(line.starts_with("    at com.example.demo."), "{line}");
        assert!(line.ends_with(")\n"), "{line}");
    }

    #[test]
    fn numbers_are_written_in_decimal() {
        let mut out = Vec::new();
        for number in [0, 7, 10, 65_535, u64::MAX] {
            push_number(&mut out, number);
            out.push(b' ');
        }
        assert_eq!(out, b"0 7 10 65535 18446744073709551615 ");
    }
}
