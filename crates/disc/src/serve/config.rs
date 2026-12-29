//! Persistent studio configuration (`<work>/studio.toml`) merged with CLI/env overrides.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "studio.toml";

/// CLI or environment overrides that take precedence over `studio.toml`.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    pub roms_dir: Option<PathBuf>,
    pub cores_dir: Option<PathBuf>,
    pub bios_dir: Option<PathBuf>,
    pub board_file: Option<PathBuf>,
    pub liner_notes_url: Option<String>,
    pub frames_out_dir: Option<PathBuf>,
    pub masters_dir: Option<PathBuf>,
    pub fonts_dir: Option<PathBuf>,
}

/// Persisted studio configuration stored in `<work>/studio.toml`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct StudioConfig {
    pub roms_dir: Option<PathBuf>,
    pub cores_dir: Option<PathBuf>,
    pub bios_dir: Option<PathBuf>,
    pub board_file: Option<PathBuf>,
    pub liner_notes_url: Option<String>,
    pub frames_out_dir: Option<PathBuf>,
    pub masters_dir: Option<PathBuf>,
    pub fonts_dir: Option<PathBuf>,
    pub auto_sync_own: bool,
    pub allow_noncommercial: bool,
    pub default_jobs: usize,
    pub default_pace: f64,
    pub setup_done: bool,
}

impl Default for StudioConfig {
    fn default() -> Self {
        StudioConfig {
            roms_dir: None,
            cores_dir: None,
            bios_dir: None,
            board_file: None,
            liner_notes_url: None,
            frames_out_dir: None,
            masters_dir: None,
            fonts_dir: None,
            auto_sync_own: false,
            allow_noncommercial: false,
            default_jobs: 4,
            default_pace: 1.0,
            setup_done: false,
        }
    }
}

/// Resolved settings combining `studio.toml`, CLI/env overrides, and defaults.
#[derive(Clone, Debug, Serialize)]
pub struct EffectiveConfig {
    pub work_dir: PathBuf,
    pub roms_dir: Option<PathBuf>,
    pub cores_dir: PathBuf,
    pub bios_dir: Option<PathBuf>,
    pub board_file: Option<PathBuf>,
    pub liner_notes_url: Option<String>,
    pub frames_out_dir: Option<PathBuf>,
    pub masters_dir: Option<PathBuf>,
    pub fonts_dir: Option<PathBuf>,
    pub auto_sync_own: bool,
    pub allow_noncommercial: bool,
    pub default_jobs: usize,
    pub default_pace: f64,
    pub setup_done: bool,
    pub pinned: PinnedFields,
}

/// Which fields are fixed by CLI flags or environment variables for this process.
#[derive(Clone, Debug, Serialize)]
pub struct PinnedFields {
    pub roms_dir: bool,
    pub cores_dir: bool,
    pub bios_dir: bool,
    pub board_file: bool,
    pub liner_notes_url: bool,
    pub frames_out_dir: bool,
    pub masters_dir: bool,
    pub fonts_dir: bool,
}

fn check_no_control(label: &str, value: &str) -> Result<(), String> {
    if value.chars().any(char::is_control) {
        return Err(format!("{label} cannot contain control characters"));
    }
    Ok(())
}

pub fn validate_url(url: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/');
    check_no_control("liner_notes_url", u)?;
    if !(u.starts_with("http://") || u.starts_with("https://")) {
        return Err("liner_notes_url must start with http:// or https://".into());
    }
    if u.len() <= 8 || u.chars().any(char::is_whitespace) {
        return Err("liner_notes_url is not a valid URL".into());
    }
    Ok(u.to_string())
}

pub fn validate_path(label: &str, raw: &Path) -> Result<PathBuf, String> {
    let s = raw.to_string_lossy();
    check_no_control(label, &s)?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} cannot be empty"));
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home).join(rest));
        }
    }
    Ok(PathBuf::from(trimmed))
}

impl StudioConfig {
    pub fn path(work: &Path) -> PathBuf {
        work.join(FILE_NAME)
    }

    pub fn load(work: &Path) -> Result<StudioConfig, String> {
        let p = Self::path(work);
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(StudioConfig::default()),
            Err(e) => return Err(format!("{}: {e}", p.display())),
        };
        let cfg: StudioConfig = toml::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), String> {
        for (lbl, opt) in [
            ("roms_dir", &self.roms_dir),
            ("cores_dir", &self.cores_dir),
            ("bios_dir", &self.bios_dir),
            ("board_file", &self.board_file),
            ("frames_out_dir", &self.frames_out_dir),
            ("masters_dir", &self.masters_dir),
            ("fonts_dir", &self.fonts_dir),
        ] {
            if let Some(p) = opt {
                validate_path(lbl, p)?;
            }
        }
        if let Some(u) = &self.liner_notes_url {
            if !u.trim().is_empty() {
                validate_url(u)?;
            }
        }
        if !(1..=32).contains(&self.default_jobs) {
            return Err("default_jobs must be between 1 and 32".into());
        }
        if !self.default_pace.is_finite() || !(0.0..=10.0).contains(&self.default_pace) {
            return Err("default_pace must be between 0.0 and 10.0".into());
        }
        Ok(())
    }

    pub fn save(&self, work: &Path) -> Result<(), String> {
        self.validate()?;
        let text = self.to_toml();
        let reparsed: StudioConfig = toml::from_str(&text).map_err(|e| format!("invalid generated config: {e}"))?;
        reparsed.validate()?;
        std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
        let p = Self::path(work);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let tmp = work.join(format!("{FILE_NAME}.{}.{stamp}.tmp", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, text) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        if let Err(e) = std::fs::rename(&tmp, &p) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        Ok(())
    }

    fn to_toml(&self) -> String {
        let mut out = String::from("# Picture Disc Studio configuration\n");
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let push_opt = |out: &mut String, key: &str, val: Option<&str>| {
            if let Some(v) = val.filter(|s| !s.trim().is_empty()) {
                out.push_str(&format!("{key} = \"{}\"\n", esc(v.trim())));
            }
        };
        let pstr = |p: &Option<PathBuf>| p.as_ref().map(|x| x.to_string_lossy().into_owned());
        let (r, c, b, bd, f, m, fo) = (
            pstr(&self.roms_dir),
            pstr(&self.cores_dir),
            pstr(&self.bios_dir),
            pstr(&self.board_file),
            pstr(&self.frames_out_dir),
            pstr(&self.masters_dir),
            pstr(&self.fonts_dir),
        );
        push_opt(&mut out, "roms_dir", r.as_deref());
        push_opt(&mut out, "cores_dir", c.as_deref());
        push_opt(&mut out, "bios_dir", b.as_deref());
        push_opt(&mut out, "board_file", bd.as_deref());
        push_opt(&mut out, "liner_notes_url", self.liner_notes_url.as_deref());
        push_opt(&mut out, "frames_out_dir", f.as_deref());
        push_opt(&mut out, "masters_dir", m.as_deref());
        push_opt(&mut out, "fonts_dir", fo.as_deref());
        out.push_str(&format!("auto_sync_own = {}\n", self.auto_sync_own));
        out.push_str(&format!("allow_noncommercial = {}\n", self.allow_noncommercial));
        out.push_str(&format!("default_jobs = {}\n", self.default_jobs));
        out.push_str(&format!("default_pace = {}\n", format_pace(self.default_pace)));
        out.push_str(&format!("setup_done = {}\n", self.setup_done));
        out
    }

    pub fn resolve(&self, work: &Path, ov: &Overrides) -> EffectiveConfig {
        let cores_dir = ov.cores_dir.clone().or_else(|| self.cores_dir.clone()).unwrap_or_else(|| work.join("cores"));
        EffectiveConfig {
            work_dir: work.to_path_buf(),
            roms_dir: ov.roms_dir.clone().or_else(|| self.roms_dir.clone()),
            cores_dir,
            bios_dir: ov.bios_dir.clone().or_else(|| self.bios_dir.clone()),
            board_file: ov.board_file.clone().or_else(|| self.board_file.clone()),
            liner_notes_url: ov.liner_notes_url.clone().or_else(|| self.liner_notes_url.clone()),
            frames_out_dir: ov.frames_out_dir.clone().or_else(|| self.frames_out_dir.clone()),
            masters_dir: ov.masters_dir.clone().or_else(|| self.masters_dir.clone()),
            fonts_dir: ov.fonts_dir.clone().or_else(|| self.fonts_dir.clone()),
            auto_sync_own: self.auto_sync_own,
            allow_noncommercial: self.allow_noncommercial,
            default_jobs: self.default_jobs,
            default_pace: self.default_pace,
            setup_done: self.setup_done,
            pinned: PinnedFields {
                roms_dir: ov.roms_dir.is_some(),
                cores_dir: ov.cores_dir.is_some(),
                bios_dir: ov.bios_dir.is_some(),
                board_file: ov.board_file.is_some(),
                liner_notes_url: ov.liner_notes_url.is_some(),
                frames_out_dir: ov.frames_out_dir.is_some(),
                masters_dir: ov.masters_dir.is_some(),
                fonts_dir: ov.fonts_dir.is_some(),
            },
        }
    }
}

fn format_pace(p: f64) -> String {
    if p.fract() == 0.0 {
        format!("{p:.1}")
    } else {
        let s = format!("{p:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
