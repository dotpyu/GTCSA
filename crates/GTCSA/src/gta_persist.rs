//! File-backed GTA profile store.
//!
//! The SFU `PlayerVault` covers durable stash credits/items, but the open city
//! also owns wallet cash, reputation and mission counters, which the v3 stash
//! payload has no field for. This store implements [`GtaStashStore`] on top of a
//! small JSON file so a restart keeps all of it. It stays behind the same trait,
//! so swapping in the Worker vault later needs no rules change.

use std::fs;
use std::path::{Path, PathBuf};

use crate::modes::{GtaProfile, GtaStash, GtaStashStore};

/// Default on-disk location when `GTCSA_GTA_SAVE` is not set.
fn default_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let mut path = PathBuf::from(home);
        path.push(".gtcsa");
        path.push("gta_profile.json");
        return path;
    }
    PathBuf::from("gta_profile.json")
}

/// JSON-file profile store. `GTCSA_GTA_SAVE=<path>` overrides the location.
pub struct FileGtaStash {
    path: PathBuf,
    profile: GtaProfile,
}

impl FileGtaStash {
    /// Opens (and reads) the default save path.
    pub fn open() -> Self {
        let path = std::env::var_os("GTCSA_GTA_SAVE")
            .map(PathBuf::from)
            .unwrap_or_else(default_path);
        Self::at(path)
    }

    /// Opens a specific path; used by tests and screenshot runs.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let profile = read_profile(&path).unwrap_or_default();
        Self { path, profile }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn read_profile(path: &Path) -> Option<GtaProfile> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_profile(path: &Path, profile: &GtaProfile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|err| format!("gta save dir: {err}"))?;
        }
    }
    let json = serde_json::to_string_pretty(profile).map_err(|err| format!("gta save: {err}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|err| format!("gta save write: {err}"))?;
    fs::rename(&tmp, path).map_err(|err| format!("gta save rename: {err}"))?;
    Ok(())
}

impl GtaStashStore for FileGtaStash {
    fn load(&self) -> GtaStash {
        self.profile.stash.clone()
    }

    fn save(&mut self, stash: &GtaStash) -> Result<(), String> {
        self.profile.stash = stash.clone();
        write_profile(&self.path, &self.profile)
    }

    fn load_profile(&self) -> GtaProfile {
        self.profile.clone()
    }

    fn save_profile(&mut self, profile: &GtaProfile) -> Result<(), String> {
        self.profile = profile.clone();
        write_profile(&self.path, &self.profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "gtcsa-gta-{tag}-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        path
    }

    #[test]
    fn missing_file_loads_the_starting_profile() {
        let path = temp_path("missing");
        let store = FileGtaStash::at(&path);
        let profile = store.load_profile();
        assert_eq!(profile.cash, crate::modes::GTA_STARTING_CASH);
        assert_eq!(profile.reputation, crate::modes::GTA_STARTING_REPUTATION);
        assert_eq!(profile.stash.credits, 0);
    }

    #[test]
    fn profile_survives_a_reopen_of_the_store() {
        let path = temp_path("reopen");
        {
            let mut store = FileGtaStash::at(&path);
            store
                .save_profile(&GtaProfile {
                    cash: 5_400,
                    reputation: 88,
                    stash: GtaStash {
                        credits: 1_300,
                        items: vec!["safehouse_key".to_string()],
                    },
                    missions_completed: 1,
                    events_claimed: 2,
                    appearance: Some(crate::character_custom::CharacterAppearance {
                        headwear_id: 2,
                        back_gear_id: 3,
                        ..crate::character_custom::CharacterAppearance::DEFAULT
                    }),
                })
                .expect("save profile");
        }
        let reopened = FileGtaStash::at(&path);
        let profile = reopened.load_profile();
        assert_eq!(profile.cash, 5_400);
        assert_eq!(profile.reputation, 88);
        assert_eq!(profile.stash.credits, 1_300);
        assert_eq!(profile.stash.items, vec!["safehouse_key".to_string()]);
        assert_eq!(profile.missions_completed, 1);
        assert_eq!(profile.events_claimed, 2);
        // The outfit survives the reopen with its headwear / back gear intact.
        let appearance = profile.appearance.expect("stored appearance");
        assert_eq!(appearance.headwear_id, 2);
        assert_eq!(appearance.back_gear_id, 3);
        // Stash-only saves keep the wallet half intact.
        let mut store = FileGtaStash::at(&path);
        store
            .save(&GtaStash {
                credits: 999,
                items: vec![],
            })
            .expect("save stash");
        let store = FileGtaStash::at(&path);
        assert_eq!(store.load().credits, 999);
        assert_eq!(store.load_profile().cash, 5_400);
        let _ = fs::remove_file(&path);
    }
}
