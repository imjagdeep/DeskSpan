//! DeskSpan's settings, kept as settings.json in the app's data folder.

use crate::quality::Quality;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The port receivers connect to unless the user picks another.
pub const DEFAULT_PORT: u16 = 47800;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// TCP port of the receiver page and signalling.
    pub port: u16,
    /// Off: only home/office network addresses and this computer. On: every
    /// network, including VPNs like Tailscale.
    pub listen_everywhere: bool,
    /// Start sharing as soon as DeskSpan starts (trusted devices reconnect).
    pub start_on_launch: bool,
    /// Set after the first start, when "start with the computer" was offered.
    pub autostart_applied: bool,
    /// Set once "share when DeskSpan starts" was turned on, so phones and
    /// tablets find this computer without a click here first.
    pub easy_applied: bool,
    /// Set once the old standard picture (30 fps) became the new one.
    pub smooth_applied: bool,
    /// Android phones by USB cable (adb) were set up.
    pub usb_cable: bool,
    /// Send the computer's sound to the devices (Windows, macOS).
    pub sound: bool,
    /// Devices become an extra display; off: they show a copy.
    pub extend: bool,
    /// Newly allowed devices may use touch, pen, mouse and keys here.
    pub control: bool,
    /// The picture for the main screen and for devices without their own.
    pub picture: Quality,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            port: DEFAULT_PORT,
            listen_everywhere: false,
            start_on_launch: false,
            autostart_applied: false,
            easy_applied: false,
            smooth_applied: false,
            usb_cable: false,
            sound: true,
            extend: true,
            control: false,
            picture: Quality::default(),
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join("settings.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("{} is not valid, using defaults: {e}", path.display());
                Settings::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(e) => {
                tracing::warn!("cannot read {}: {e}", path.display());
                Settings::default()
            }
        }
    }

    /// Write through a temp file so a crash can't leave half a file.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = dir.join("settings.json.tmp");
        std::fs::write(&tmp, json).map_err(|e| format!("cannot write settings: {e}"))?;
        std::fs::rename(&tmp, dir.join("settings.json"))
            .map_err(|e| format!("cannot save settings: {e}"))
    }

    /// Once: whoever still has the old standard picture gets today's (a Mac now
    /// manages 60 fps). A choice of their own stays.
    pub fn smooth(&mut self) {
        self.smooth_applied = true;
        let old = Quality {
            fps: 30,
            ..Quality::default()
        };
        if self.picture == old {
            self.picture = Quality::default();
        }
    }

    /// Ports below 1024 need admin rights on Linux/macOS.
    pub fn clamp(mut self) -> Settings {
        if self.port < 1024 {
            self.port = DEFAULT_PORT;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults_for_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()).port, DEFAULT_PORT);
        let s = Settings {
            port: 50000,
            listen_everywhere: true,
            ..Settings::default()
        };
        s.save(dir.path()).unwrap();
        let back = Settings::load(dir.path());
        assert_eq!(back.port, 50000);
        assert!(back.listen_everywhere);
        std::fs::write(dir.path().join("settings.json"), r#"{"port":48000}"#).unwrap();
        let old = Settings::load(dir.path());
        assert_eq!(old.port, 48000);
        assert!(!old.start_on_launch);
    }

    #[test]
    fn only_the_old_standard_picture_gets_smoother() {
        let with = |picture| {
            let mut s = Settings {
                picture,
                ..Settings::default()
            };
            s.smooth();
            assert!(s.smooth_applied);
            s.picture
        };
        let old = Quality {
            fps: 30,
            ..Quality::default()
        };
        assert_eq!(with(old), Quality::default());
        let own = Quality { saver: true, ..old };
        assert_eq!(with(own), own);
    }

    #[test]
    fn low_ports_fall_back() {
        let s = Settings {
            port: 80,
            ..Settings::default()
        }
        .clamp();
        assert_eq!(s.port, DEFAULT_PORT);
    }
}
