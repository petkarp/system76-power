// Copyright 2022 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

use crate::{util::write_value, Profile};
use concat_in_place::strcat;
use std::{
    fmt::Write,
    fs::{self, File},
    io::{self, Read, Write as _},
    path::Path,
};

pub(crate) const POLICIES: &str = "/sys/devices/system/cpu/cpufreq";

pub fn set(profile: Profile, max_percent: u8) {
    for err in apply(Path::new(POLICIES), profile, max_percent) {
        log::warn!("{}", err);
    }
}

pub(crate) fn apply(root: &Path, profile: Profile, max_percent: u8) -> Vec<io::Error> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => return vec![e],
    };
    let mut errors = Vec::new();
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(err) => {
                errors.push(err);
                continue;
            }
        };
        // One policy can cover several CPUs. IDs need not be contiguous or start at zero.
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("policy"))
            .and_then(|n| n.parse::<usize>().ok())
            .is_none()
        {
            continue;
        }
        if let Err(e) = apply_policy(&path, profile, max_percent) {
            errors.push(io::Error::new(e.kind(), format!("{}: {e}", path.display())));
        }
    }
    errors
}

fn apply_policy(path: &Path, profile: Profile, max_percent: u8) -> io::Result<()> {
    let driver = fs::read_to_string(path.join("scaling_driver"))?;
    let driver = driver.trim();
    let (governor, epp) = settings(driver, profile);
    if !driver.starts_with("amd-pstate") {
        let frequency = |name: &str| -> io::Result<u64> {
            fs::read_to_string(path.join(name))?
                .trim()
                .parse()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, name.to_owned()))
        };
        let min = frequency("cpuinfo_min_freq")?;
        let max = frequency("cpuinfo_max_freq")?;
        let limit = (max * u64::from(max_percent.min(100)) / 100).max(min);
        write_policy(path, "scaling_min_freq", min)?;
        write_policy(path, "scaling_max_freq", limit)?;
    }
    write_policy(path, "scaling_governor", governor)?;
    if let Some(preference) = epp {
        write_policy(path, "energy_performance_preference", preference)?;
    }
    Ok(())
}

fn write_policy(path: &Path, name: &str, value: impl std::fmt::Display) -> io::Result<()> {
    // Don't silently mark the profile successful when a policy write fails.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path.join(name))
        .map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))?;
    write!(file, "{value}").map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))
}

fn settings(driver: &str, profile: Profile) -> (&'static str, Option<&'static str>) {
    // The profile for the `energy_performance_preference`.
    let mut epp = None;

    // Decide the scaling governor to use with this profile.
    let governor = match profile {
        // Prefer battery life over efficiency
        Profile::Battery => match driver {
            "amd-pstate" | "intel_pstate" => "powersave",
            "amd-pstate-epp" => {
                epp = Some("balance_power");
                "powersave"
            }
            _ => "conservative",
        },
        // The most energy-efficient profile
        Profile::Balanced => match driver {
            "amd-pstate" => "ondemand",
            "amd-pstate-epp" => {
                epp = Some("balance_performance");
                "powersave"
            }
            "intel_pstate" => "powersave",
            _ => "schedutil",
        },
        // Maximum performance
        Profile::Performance => {
            epp = (driver == "amd-pstate-epp").then_some("performance");
            "performance"
        }
    };

    (governor, epp)
}

pub struct Cpu {
    /// Stores the path of the file being accessed.
    path:        String,
    /// Know where to truncate the path.
    path_len:    usize,
    /// Scratch space for read files
    read_buffer: Vec<u8>,
}

impl Cpu {
    #[must_use]
    pub fn new(core: usize) -> Self {
        let mut path = String::with_capacity(38);
        cpu_path(&mut path, core);

        Self { path_len: path.len(), path, read_buffer: Vec::with_capacity(16) }
    }

    pub fn load(&mut self, core: usize) {
        self.path.clear();
        cpu_path(&mut self.path, core);
        self.path_len = self.path.len();
    }

    #[must_use]
    pub fn frequency_maximum(&mut self) -> Option<usize> {
        self.get_value("cpuinfo_max_freq").and_then(|value| value.parse::<usize>().ok())
    }

    #[must_use]
    pub fn frequency_minimum(&mut self) -> Option<usize> {
        self.get_value("cpuinfo_min_freq").and_then(|value| value.parse::<usize>().ok())
    }

    #[must_use]
    pub fn scaling_driver(&mut self) -> Option<&str> { self.get_value("scaling_driver") }

    pub fn set_epp(&mut self, preference: &str) {
        self.set_value("energy_performance_preference", preference);
    }

    pub fn set_frequency_maximum(&mut self, frequency: usize) {
        self.set_value("scaling_max_freq", frequency);
    }

    pub fn set_frequency_minimum(&mut self, frequency: usize) {
        self.set_value("scaling_min_freq", frequency);
    }

    pub fn set_governor(&mut self, governor: &str) { self.set_value("scaling_governor", governor); }

    fn set_value<V: std::fmt::Display>(&mut self, file: &str, value: V) {
        self.path.truncate(self.path_len);
        write_value(strcat!(&mut self.path, file), value);
    }

    fn get_value(&mut self, file: &str) -> Option<&str> {
        self.path.truncate(self.path_len);
        let mut file = match File::open(strcat!(&mut self.path, file)) {
            Ok(file) => file,
            Err(_) => return None,
        };

        self.read_buffer.clear();
        let _res = file.read_to_end(&mut self.read_buffer);

        std::str::from_utf8(&self.read_buffer).ok().map(str::trim)
    }
}

#[must_use]
pub fn num_cpus() -> Option<usize> {
    let info = fs::read_to_string("/sys/devices/system/cpu/possible").ok()?;
    // Preserve this public helper's historical highest-index convention.
    info.trim().rsplit([',', '-']).next()?.parse().ok()
}

fn cpu_path(buffer: &mut String, core: usize) {
    let _ = write!(buffer, "/sys/devices/system/cpu/cpu{}/cpufreq/", core);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(root: &Path, id: usize, max: u32) -> std::path::PathBuf {
        let dir = root.join(format!("policy{id}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("scaling_driver"), "intel_pstate\n").unwrap();
        fs::write(dir.join("cpuinfo_min_freq"), "400000").unwrap();
        fs::write(dir.join("cpuinfo_max_freq"), max.to_string()).unwrap();
        for name in ["scaling_governor", "scaling_max_freq", "scaling_min_freq"] {
            fs::write(dir.join(name), "unchanged").unwrap();
        }
        dir
    }

    #[test]
    fn single_and_sparse_policies_have_independent_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let first = policy(root, 0, 4700000);
        fs::create_dir(root.join("policy_backup")).unwrap();
        assert!(apply(root, Profile::Battery, 50).is_empty());
        let read = |dir: &Path| fs::read_to_string(dir.join("scaling_max_freq")).unwrap();
        assert_eq!(read(&first), "2350000");
        let second = policy(root, 4, 3500000);
        fs::write(second.join("cpuinfo_min_freq"), "600000").unwrap();
        assert!(apply(root, Profile::Battery, 50).is_empty());
        assert_eq!(read(&second), "1750000");
        assert_eq!(fs::read_to_string(second.join("scaling_min_freq")).unwrap(), "600000");
        for profile in [Profile::Balanced, Profile::Performance] {
            assert!(apply(root, profile, 100).is_empty());
            assert_eq!(read(&first), "4700000");
            assert_eq!(read(&second), "3500000");
        }
    }

    #[test]
    fn failed_write_is_reported_and_other_policies_still_run() {
        let tmp = tempfile::tempdir().unwrap();
        let bad = policy(tmp.path(), 3, 3500000);
        let good = policy(tmp.path(), 7, 4700000);
        fs::remove_file(bad.join("scaling_max_freq")).unwrap();
        let errors = apply(tmp.path(), Profile::Balanced, 100);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_string().contains("policy3"));
        assert_eq!(fs::read_to_string(good.join("scaling_max_freq")).unwrap(), "4700000");
    }

    #[test]
    fn amd_epp_does_not_write_frequency_bounds() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = policy(tmp.path(), 0, 3500000);
        fs::write(dir.join("scaling_driver"), "amd-pstate-epp").unwrap();
        let epp = dir.join("energy_performance_preference");
        fs::write(&epp, "").unwrap();
        assert!(apply(tmp.path(), Profile::Battery, 50).is_empty());
        assert_eq!(fs::read_to_string(epp).unwrap(), "balance_power");
        assert_eq!(fs::read_to_string(dir.join("scaling_max_freq")).unwrap(), "unchanged");
    }
}
