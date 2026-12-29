//! Picture Disc Studio server (`picture-disc serve`): full web UI covering every CLI workflow
//! as an optional sibling server to Liner Notes (`DC-03`, muted plum `#b48ead`).

pub mod api;
pub mod assets;
pub mod config;
pub mod curate;
pub mod http;
pub mod jobs;
pub mod play;
pub mod sibling;

use std::collections::HashMap;
use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::cache::{self, ReviewCache};
use crate::library;

use self::config::{EffectiveConfig, Overrides, StudioConfig};
use self::http::{Request, Response};
use self::jobs::JobManager;
use self::play::PlayManager;

const MAX_CONNECTIONS: usize = 128;
const SIBLING_CACHE_TTL: Duration = Duration::from_secs(30);

type MastersCache = Arc<Mutex<Option<(String, Arc<sibling::MastersSnapshot>)>>>;
type HashesBySys = HashMap<String, Vec<(String, String)>>;
type HashesCache = Arc<Mutex<Option<(cache::FileStamp, Arc<HashesBySys>)>>>;

pub struct Studio {
    pub work: PathBuf,
    pub hosts: Vec<String>,
    pub by_game: bool,
    pub read_only: bool,
    pub overrides: Overrides,
    pub config: Mutex<StudioConfig>,
    pub cache: Arc<ReviewCache>,
    pub write_lock: Mutex<()>,
    pub jobs: Arc<JobManager>,
    pub play: Arc<PlayManager>,
    replay_cache: Arc<Mutex<Option<(cache::FileStamp, Value)>>>,
    sibling_cache: Arc<Mutex<Option<(std::time::Instant, String, Value)>>>,
    masters_cache: MastersCache,
    hashes_cache: HashesCache,
}

impl Studio {
    pub fn new(work: PathBuf, hosts: Vec<String>, by_game: bool, read_only: bool, overrides: Overrides) -> Result<Studio, String> {
        let cfg = StudioConfig::load(&work)?;
        let replay_cache: Arc<Mutex<Option<(cache::FileStamp, Value)>>> = Arc::new(Mutex::new(None));
        let sibling_cache: Arc<Mutex<Option<(std::time::Instant, String, Value)>>> = Arc::new(Mutex::new(None));
        let masters_cache: MastersCache = Arc::new(Mutex::new(None));
        let hashes_cache: HashesCache = Arc::new(Mutex::new(None));
        let rc_clear = Arc::clone(&replay_cache);
        let sc_clear = Arc::clone(&sibling_cache);
        let mc_clear = Arc::clone(&masters_cache);
        let jobs = Arc::new(JobManager::new(Some(Arc::new(move || {
            *rc_clear.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *sc_clear.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *mc_clear.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }))));
        Ok(Studio {
            work,
            hosts,
            by_game,
            read_only,
            overrides,
            config: Mutex::new(cfg),
            cache: Arc::new(ReviewCache::default()),
            write_lock: Mutex::new(()),
            jobs,
            play: Arc::new(PlayManager::default()),
            replay_cache,
            sibling_cache,
            masters_cache,
            hashes_cache,
        })
    }

    pub fn effective(&self) -> EffectiveConfig {
        let cfg = self.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.resolve(&self.work, &self.overrides)
    }

    pub fn env_for_child(&self) -> Vec<(String, String)> {
        let eff = self.effective();
        let mut envs = vec![("PICTURE_DISC_WORK".to_string(), self.work.display().to_string())];
        if let Some(bios) = eff.bios_dir {
            envs.push(("PICTURE_DISC_BIOS".to_string(), bios.display().to_string()));
        }
        envs
    }

    pub fn verdicts_stamp(&self) -> cache::FileStamp {
        cache::FileStamp::of(&self.work.join("verdicts.tsv"))
    }

    pub fn cached_replay_summary(&self) -> Option<Value> {
        let stamp = self.verdicts_stamp();
        let g = self.replay_cache.lock().unwrap_or_else(|e| e.into_inner());
        g.as_ref().filter(|(st, _)| *st == stamp).map(|(_, v)| v.clone())
    }

    pub fn store_replay_summary(&self, expected_stamp: cache::FileStamp, full: &Value) {
        if self.verdicts_stamp() != expected_stamp {
            return;
        }
        let summary = serde_json::json!({
            "caught": full["caught"],
            "missed": full["missed"],
            "wrong": full["wrong"],
            "passed": full["passed"],
            "gone": full["gone"],
            "bad_total": full["bad_total"],
            "good_total": full["good_total"],
            "catch_rate": full["catch_rate"],
        });
        *self.replay_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((expected_stamp, summary));
    }

    pub fn invalidate_replay(&self) {
        *self.replay_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn invalidate_sibling(&self) {
        *self.sibling_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn invalidate_masters(&self) {
        *self.masters_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn masters_snapshot_cached(&self) -> Arc<sibling::MastersSnapshot> {
        let eff = self.effective();
        let fp = sibling::masters_fingerprint(eff.masters_dir.as_deref());
        {
            let g = self.masters_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((k, v)) = g.as_ref() {
                if *k == fp {
                    return Arc::clone(v);
                }
            }
        }
        let snap = Arc::new(sibling::load_masters_snapshot(eff.masters_dir.as_deref()));
        *self.masters_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((fp, Arc::clone(&snap)));
        snap
    }

    pub fn hashes_by_sys_cached(&self) -> Arc<HashesBySys> {
        let stamp = cache::FileStamp::of(&self.work.join("hashes.jsonl"));
        {
            let g = self.hashes_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((st, v)) = g.as_ref() {
                if *st == stamp {
                    return Arc::clone(v);
                }
            }
        }
        let mut by_sys: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
        if stamp.exists {
            let hashes = library::Hashes::new(&self.work);
            for e in hashes.files() {
                if e.error.as_deref().is_some_and(|s| !s.is_empty()) {
                    continue;
                }
                let Some(sys) = e.system.as_deref().filter(|s| !s.is_empty()) else { continue };
                let Some(sha_raw) = e.sha1.as_deref().filter(|s| s.len() == 40) else { continue };
                let sha = sha_raw.to_ascii_lowercase();
                if seen.insert((sys.to_string(), sha.clone())) {
                    by_sys.entry(sys.to_string()).or_default().push((sha, e.path.clone()));
                }
            }
        }
        let arc = Arc::new(by_sys);
        *self.hashes_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((stamp, Arc::clone(&arc)));
        arc
    }

    pub fn sibling_status_cached(&self) -> Value {
        let eff = self.effective();
        let key = format!(
            "{}|{}",
            eff.liner_notes_url.as_deref().unwrap_or(""),
            eff.frames_out_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
        );
        {
            let g = self.sibling_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, k, v)) = g.as_ref() {
                if *k == key && at.elapsed() < SIBLING_CACHE_TTL {
                    return v.clone();
                }
            }
        }
        let fresh = sibling::sibling_status(eff.liner_notes_url.as_deref(), eff.frames_out_dir.as_deref());
        *self.sibling_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), key, fresh.clone()));
        fresh
    }

    pub fn shutdown(&self) {
        self.jobs.shutdown();
        self.play.shutdown();
    }

    /// Answer a single request (also used directly in integration tests).
    pub fn handle_request(&self, req: &Request) -> Response {
        if let Some(blocked) = http::check_security(req, &self.hosts, self.read_only) {
            return blocked;
        }
        let parts: Vec<&str> = req.path.split('/').skip(1).collect();
        match parts.as_slice() {
            ["api", ..] => api::dispatch(self, req, &parts),
            ["assets", name] => assets::serve_asset(name).unwrap_or_else(|| Response::err(404, "Asset not found.")),
            ["fonts", name] => {
                let eff = self.effective();
                assets::serve_font(eff.fonts_dir.as_deref(), name)
            }
            ["frames", system, sha1, name] => self.serve_frame(system, sha1, name),
            [""] | ["summary"] | ["adult"] | ["all"] => Response::text(200, "text/html; charset=utf-8", assets::INDEX_HTML, "no-store"),
            [sys] if curate::known_system(sys) => Response::text(200, "text/html; charset=utf-8", assets::INDEX_HTML, "no-store"),
            _ => Response::err(404, "Nothing here."),
        }
    }

    fn serve_frame(&self, system: &str, sha1: &str, name: &str) -> Response {
        let take = name.strip_suffix(".png").unwrap_or("");
        if !curate::known_system(system) || !curate::is_sha1(sha1) || take.is_empty() || !take.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Response::err(404, "No such frame.");
        }
        let path = self.work.join("frames").join(system).join(sha1.to_ascii_lowercase()).join(name);
        match std::fs::read(path) {
            Ok(png) => Response::text(200, "image/png", png, "private, max-age=31536000, immutable"),
            Err(_) => Response::err(404, "No such frame."),
        }
    }
}

/// Serve until the listener stops, handling each connection on a bounded thread counter.
pub fn run(studio: Studio, listener: &TcpListener) {
    if !studio.read_only {
        play::sweep_stale_dirs(&studio.work);
    }
    let studio = Arc::new(studio);
    // Background idle reaper for abandoned Hand-Play sessions.
    let reaper_play = Arc::clone(&studio.play);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        reaper_play.reap_idle();
    });
    // Warm verdicts/replay summary asynchronously so first page load stays snappy.
    let warm = Arc::clone(&studio);
    std::thread::spawn(move || {
        let _ = warm.cache.verdicts(&warm.work);
        let stamp = warm.verdicts_stamp();
        if let Ok(rep) = curate::replay_json(&warm.work) {
            warm.store_replay_summary(stamp, &rep);
        }
    });
    let open = Arc::new(());
    for mut stream in listener.incoming().flatten() {
        if Arc::strong_count(&open) > MAX_CONNECTIONS {
            let _ = stream.write_all(
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\nContent-Length: 30\r\n\r\n{\"error\":\"Server busy (503).\"}",
            );
            continue;
        }
        let (st, tok) = (Arc::clone(&studio), Arc::clone(&open));
        std::thread::spawn(move || {
            let _tok = tok;
            let _ = http::serve_connection(stream, |req| st.handle_request(req));
        });
    }
    studio.shutdown();
}
