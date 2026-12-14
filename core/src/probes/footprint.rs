//! `top -l 1 -stats pid,mem` → physical footprint per PID.
//!
//! `top`'s MEM column is the physical footprint, the same figure Activity
//! Monitor shows as "Memory". RSS from `ps` leaves out compressed and
//! swapped-out pages, so a process that macOS has already squeezed into
//! the compressor looks small there while it still holds the memory. For
//! "which group is eating the RAM" that is exactly the wrong way round.
//!
//! Values carry a unit suffix (`B`, `K`, `M`, `G`) and, after the first
//! sample, a trailing `+`/`-` trend marker that has to be stripped.

use std::collections::HashMap;
use std::time::Duration;

use crate::error::VitalsError;

const COMMAND: &str = "top -l 1 -stats pid,mem";
const TIMEOUT: Duration = Duration::from_secs(8);

pub fn read() -> Result<HashMap<u32, u64>, VitalsError> {
    let raw = super::shell::run_with_timeout("top", &["-l", "1", "-stats", "pid,mem"], TIMEOUT)?;
    parse(&raw)
}

fn parse(raw: &str) -> Result<HashMap<u32, u64>, VitalsError> {
    let mut lines = raw.lines();
    lines
        .by_ref()
        .find(|line| line.split_whitespace().next() == Some("PID"))
        .ok_or_else(|| VitalsError::parse(COMMAND, "missing PID/MEM header"))?;

    let mut footprints = HashMap::new();
    for line in lines {
        let mut fields = line.split_whitespace();
        let (Some(pid), Some(mem)) = (fields.next(), fields.next()) else {
            continue;
        };
        // Lines that don't parse are skipped rather than failing the
        // whole probe: `top` interleaves the odd process whose name or
        // value it couldn't read, and one unreadable row shouldn't take
        // every other process's footprint with it.
        if let (Ok(pid), Some(bytes)) = (pid.parse::<u32>(), parse_size(mem)) {
            footprints.insert(pid, bytes);
        }
    }
    Ok(footprints)
}

fn parse_size(raw: &str) -> Option<u64> {
    let trimmed = raw.trim_end_matches(['+', '-']);
    let unit_at = trimmed.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = trimmed.split_at(unit_at);
    let value: f64 = number.parse().ok()?;
    let factor = match unit {
        "B" => 1.0,
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((value * factor).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape of `top -l 1 -stats pid,mem` on macOS 15: a summary block,
    /// a blank line, then the column header and one row per process.
    const OUTPUT: &str = "Processes: 712 total, 3 running, 709 sleeping, 3917 threads\n\
        2026/12/12 19:30:01\n\
        Load Avg: 3.12, 2.88, 2.71\n\
        PhysMem: 23G used (3018M wired, 5120M compressor), 612M unused.\n\
        \n\
        PID    MEM\n\
        48213  5487M+\n\
        40078  731M\n\
        1      14M\n\
        612    1536K-\n\
        99     0B\n\
        700    2G\n";

    #[test]
    fn parses_megabytes_with_trend_marker() {
        let footprints = parse(OUTPUT).unwrap();
        assert_eq!(footprints[&48213], 5487 * 1024 * 1024);
    }

    #[test]
    fn parses_kilobytes_gigabytes_and_bytes() {
        let footprints = parse(OUTPUT).unwrap();
        assert_eq!(footprints[&612], 1536 * 1024);
        assert_eq!(footprints[&700], 2 * 1024 * 1024 * 1024);
        assert_eq!(footprints[&99], 0);
    }

    #[test]
    fn reads_every_process_row_after_the_header() {
        assert_eq!(parse(OUTPUT).unwrap().len(), 6);
    }

    #[test]
    fn skips_unreadable_rows_instead_of_failing() {
        let raw = "PID MEM\n12 N/A\n13 10M\n";
        let footprints = parse(raw).unwrap();
        assert_eq!(footprints.len(), 1);
        assert_eq!(footprints[&13], 10 * 1024 * 1024);
    }

    #[test]
    fn rejects_output_without_a_header() {
        let err = parse("Processes: 1 total\n").unwrap_err();
        assert!(matches!(err, VitalsError::ParseError { .. }));
    }

    #[test]
    fn parses_fractional_values() {
        assert_eq!(parse_size("1.5G"), Some(1_610_612_736));
    }
}
