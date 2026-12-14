//! The last 30 minutes of footprint per group, kept on disk so growth can
//! be measured across separate calls (the CLI is one-shot, the app calls
//! in through FFI every few seconds) and so the window before a freeze
//! survives the reboot that ends it.
//!
//! A session is the app's lifetime. The app marks it clean on quit; if
//! the next start finds it still open, the Mac froze, crashed or lost
//! power, and the samples just before that moment become a
//! [`PostMortem`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::VitalsError;
use crate::types::{Group, GroupGrowth, PostMortem, PressureLevel};

const FILE_VERSION: u32 = 1;
/// How far back samples are kept.
pub const KEEP_SECONDS: i64 = 30 * 60;
/// The span growth is measured over, here and in the post-mortem.
pub const GROWTH_WINDOW_SECONDS: i64 = 10 * 60;
/// Below this much history, growth is reported as unknown rather than
/// guessed from two samples a few seconds apart.
pub const MIN_GROWTH_BASIS_SECONDS: i64 = 60;
/// Samples closer together than this are not stored.
const MIN_STEP_SECONDS: i64 = 8;
const MAX_POST_MORTEM_GROUPS: usize = 5;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub version: u32,
    pub session: Option<Session>,
    pub samples: Vec<Sample>,
    /// Kept until the next incident replaces it, so the app can show it
    /// again after the first launch that detected it.
    pub last_incident: Option<PostMortem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub started_at: i64,
    pub clean_exit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// Unix seconds.
    pub t: i64,
    pub pressure_level: PressureLevel,
    pub groups: BTreeMap<String, Point>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub name: String,
    pub bytes: u64,
}

impl Sample {
    pub fn from_groups(t: i64, pressure_level: PressureLevel, groups: &[Group]) -> Self {
        Sample {
            t,
            pressure_level,
            groups: groups
                .iter()
                .map(|g| {
                    let point = Point {
                        name: g.name.clone(),
                        bytes: g.footprint_bytes,
                    };
                    (g.id.clone(), point)
                })
                .collect(),
        }
    }
}

impl History {
    /// Growth per group id over the last [`GROWTH_WINDOW_SECONDS`],
    /// measured from the oldest stored sample inside the window to
    /// `current`, plus how many seconds that covers. A group absent from
    /// the baseline sample started inside the window and counts from 0.
    pub fn growth(&self, current: &Sample) -> (BTreeMap<String, i64>, u64) {
        let Some(baseline) = self.baseline_for(current.t) else {
            return (BTreeMap::new(), 0);
        };
        let basis = current.t - baseline.t;
        if basis < MIN_GROWTH_BASIS_SECONDS {
            return (BTreeMap::new(), basis.max(0) as u64);
        }
        let growth = current
            .groups
            .iter()
            .map(|(id, point)| {
                let before = baseline.groups.get(id).map(|p| p.bytes).unwrap_or(0);
                (id.clone(), point.bytes as i64 - before as i64)
            })
            .collect();
        (growth, basis as u64)
    }

    fn baseline_for(&self, now: i64) -> Option<&Sample> {
        self.samples
            .iter()
            .find(|s| s.t >= now - GROWTH_WINDOW_SECONDS && s.t < now)
    }

    pub fn record(&mut self, sample: Sample) {
        self.version = FILE_VERSION;
        let too_close = self
            .samples
            .last()
            .is_some_and(|last| sample.t - last.t < MIN_STEP_SECONDS);
        let cutoff = sample.t - KEEP_SECONDS;
        if !too_close {
            self.samples.push(sample);
        }
        self.samples.retain(|s| s.t >= cutoff);
    }

    /// Opens a new session. Returns the post-mortem of the previous one
    /// if it never marked itself clean.
    pub fn start_session(&mut self, now: i64) -> Option<PostMortem> {
        let previous_was_unclean = self.session.as_ref().is_some_and(|s| !s.clean_exit);
        let incident = if previous_was_unclean {
            self.post_mortem()
        } else {
            None
        };
        if let Some(incident) = &incident {
            self.last_incident = Some(incident.clone());
        }
        // The old samples belong to the session that ended; growth in the
        // new one must not be measured against them.
        self.samples.clear();
        self.session = Some(Session {
            started_at: now,
            clean_exit: false,
        });
        self.version = FILE_VERSION;
        incident
    }

    pub fn end_session(&mut self) {
        if let Some(session) = &mut self.session {
            session.clean_exit = true;
        }
    }

    /// What grew in the [`GROWTH_WINDOW_SECONDS`] before the last sample.
    pub fn post_mortem(&self) -> Option<PostMortem> {
        let last = self.samples.last()?;
        let (growth, window_seconds) = self.growth(last);
        let mut grew: Vec<GroupGrowth> = growth
            .into_iter()
            .filter(|(_, bytes)| *bytes > 0)
            .filter_map(|(id, growth_bytes)| {
                let point = last.groups.get(&id)?;
                Some(GroupGrowth {
                    name: point.name.clone(),
                    footprint_bytes: point.bytes,
                    growth_bytes,
                })
            })
            .collect();
        grew.sort_by_key(|item| std::cmp::Reverse(item.growth_bytes));
        grew.truncate(MAX_POST_MORTEM_GROUPS);

        Some(PostMortem {
            ended_at: rfc3339(last.t),
            pressure_level: last.pressure_level,
            window_seconds,
            grew,
        })
    }
}

/// `~/Library/Application Support/vitals/history.json`.
pub fn default_path() -> Result<PathBuf, VitalsError> {
    let home = std::env::var("HOME").map_err(|_| VitalsError::Io {
        path: "~/Library/Application Support/vitals".to_string(),
        source: std::io::Error::new(std::io::ErrorKind::NotFound, "HOME is not set"),
    })?;
    Ok(PathBuf::from(home).join("Library/Application Support/vitals/history.json"))
}

/// A missing or unreadable file starts a fresh history: losing 30 minutes
/// of samples is better than a monitor that stops working over a corrupt
/// cache file.
pub fn load(path: &Path) -> History {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Written to a temporary file and renamed into place, so a crash mid-
/// write (the very case this file exists for) can't leave it half-written.
pub fn save(path: &Path, history: &History) -> Result<(), VitalsError> {
    let io_error = |source| VitalsError::Io {
        path: path.display().to_string(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io_error)?;
    }
    let json = serde_json::to_string(history).map_err(|err| VitalsError::Io {
        path: path.display().to_string(),
        source: std::io::Error::other(err),
    })?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(io_error)?;
    std::fs::rename(&tmp, path).map_err(io_error)
}

/// Opens a session for a long-running caller (the app). Returns the
/// post-mortem of the previous session if it never closed cleanly.
pub fn open_session(path: &Path) -> Result<Option<PostMortem>, VitalsError> {
    let mut history = load(path);
    let incident = history.start_session(now());
    save(path, &history)?;
    Ok(incident)
}

/// Marks the current session as ended on purpose (the app quitting), so
/// the next start doesn't report it as an incident.
pub fn close_session(path: &Path) -> Result<(), VitalsError> {
    let mut history = load(path);
    history.end_session();
    save(path, &history)
}

/// The most recent incident detected by [`open_session`], kept until a
/// newer one replaces it.
pub fn last_incident(path: &Path) -> Option<PostMortem> {
    load(path).last_incident
}

pub fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

pub fn rfc3339(unix_seconds: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(unix_seconds)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    fn sample(t: i64, groups: &[(&str, u64)]) -> Sample {
        Sample {
            t,
            pressure_level: PressureLevel::Normal,
            groups: groups
                .iter()
                .map(|(id, bytes)| {
                    let point = Point {
                        name: id.to_string(),
                        bytes: *bytes,
                    };
                    (id.to_string(), point)
                })
                .collect(),
        }
    }

    fn history_with(samples: Vec<Sample>) -> History {
        History {
            samples,
            ..Default::default()
        }
    }

    #[test]
    fn growth_is_measured_from_the_oldest_sample_inside_the_window() {
        let history = history_with(vec![
            sample(0, &[("app:PhpStorm", GB)]),
            sample(400, &[("app:PhpStorm", 2 * GB)]),
            sample(700, &[("app:PhpStorm", 3 * GB)]),
        ]);
        let (growth, basis) = history.growth(&sample(1000, &[("app:PhpStorm", 4 * GB)]));
        assert_eq!(basis, 600);
        assert_eq!(growth["app:PhpStorm"], 2 * GB as i64);
    }

    #[test]
    fn growth_is_unknown_with_less_than_a_minute_of_history() {
        let history = history_with(vec![sample(970, &[("app:PhpStorm", GB)])]);
        let (growth, basis) = history.growth(&sample(1000, &[("app:PhpStorm", 2 * GB)]));
        assert!(growth.is_empty());
        assert_eq!(basis, 30);
    }

    #[test]
    fn a_group_that_started_inside_the_window_counts_from_zero() {
        let history = history_with(vec![sample(500, &[])]);
        let (growth, _) = history.growth(&sample(1000, &[("containers", 3 * GB)]));
        assert_eq!(growth["containers"], 3 * GB as i64);
    }

    #[test]
    fn shrinking_is_negative_growth() {
        let history = history_with(vec![sample(500, &[("containers", 5 * GB)])]);
        let (growth, _) = history.growth(&sample(1000, &[("containers", 2 * GB)]));
        assert_eq!(growth["containers"], -3 * GB as i64);
    }

    #[test]
    fn record_drops_samples_older_than_half_an_hour() {
        let mut history = history_with(vec![sample(0, &[]), sample(100, &[])]);
        history.record(sample(1850, &[]));
        assert_eq!(
            history.samples.iter().map(|s| s.t).collect::<Vec<_>>(),
            vec![100, 1850]
        );
    }

    #[test]
    fn record_skips_a_sample_taken_right_after_the_last_one() {
        let mut history = history_with(vec![sample(100, &[])]);
        history.record(sample(103, &[]));
        assert_eq!(history.samples.len(), 1);
    }

    #[test]
    fn an_unclean_previous_session_yields_a_post_mortem() {
        let mut history = history_with(vec![
            sample(1000, &[("containers", 3 * GB), ("app:PhpStorm", 3 * GB)]),
            sample(1600, &[("containers", 6 * GB), ("app:PhpStorm", 5 * GB)]),
        ]);
        history.samples[1].pressure_level = PressureLevel::Critical;
        history.session = Some(Session {
            started_at: 900,
            clean_exit: false,
        });

        let incident = history
            .start_session(5000)
            .expect("previous session was unclean");

        assert_eq!(incident.pressure_level, PressureLevel::Critical);
        assert_eq!(incident.window_seconds, 600);
        assert_eq!(incident.grew[0].name, "containers");
        assert_eq!(incident.grew[0].growth_bytes, 3 * GB as i64);
        assert_eq!(incident.grew[1].name, "app:PhpStorm");
        assert_eq!(history.last_incident, Some(incident));
        assert!(
            history.samples.is_empty(),
            "a new session starts without old samples"
        );
    }

    #[test]
    fn a_clean_previous_session_yields_nothing() {
        let mut history = history_with(vec![sample(1000, &[]), sample(1600, &[])]);
        history.session = Some(Session {
            started_at: 900,
            clean_exit: false,
        });
        history.end_session();
        assert!(history.start_session(5000).is_none());
        assert!(history.last_incident.is_none());
    }

    #[test]
    fn the_first_session_ever_yields_nothing() {
        assert!(History::default().start_session(5000).is_none());
    }

    #[test]
    fn post_mortem_leaves_out_groups_that_did_not_grow() {
        let history = history_with(vec![
            sample(1000, &[("a", 2 * GB), ("b", 2 * GB)]),
            sample(1600, &[("a", GB), ("b", 3 * GB)]),
        ]);
        let incident = history.post_mortem().unwrap();
        assert_eq!(incident.grew.len(), 1);
        assert_eq!(incident.grew[0].name, "b");
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = std::env::temp_dir().join(format!("vitals-history-{}", std::process::id()));
        let path = dir.join("nested/history.json");
        let mut history = history_with(vec![sample(1000, &[("a", GB)])]);
        history.start_session(1000);
        history.record(sample(1010, &[("a", GB)]));

        save(&path, &history).unwrap();
        assert_eq!(load(&path), history);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_corrupt_file_starts_a_fresh_history() {
        let dir = std::env::temp_dir().join(format!("vitals-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        std::fs::write(&path, "{not json").unwrap();

        assert_eq!(load(&path), History::default());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn formats_unix_seconds_as_rfc3339() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
    }
}
