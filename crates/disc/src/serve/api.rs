//! HTTP `/api/*` dispatchers for Picture Disc Studio (`picture-disc serve`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::config::{validate_path, validate_url};
use super::curate;
use super::http::{parse_query, Request, Response};
use super::jobs;
use super::play;
use super::sibling;
use super::Studio;
use crate::cores;
use crate::systems;
use crate::verify;

static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn temp_stamp() -> String {
    let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{}-{ns}-{seq}", std::process::id())
}

fn enqueue_job(s: &Studio, queue_key: &str, kind: &str, label: &str, args: Vec<String>, temp_cleanup: Vec<PathBuf>) -> Response {
    let spec = jobs::JobSpec {
        queue_key: queue_key.to_string(),
        kind: kind.to_string(),
        label: label.to_string(),
        args,
        env_vars: s.env_for_child(),
        temp_cleanup,
    };
    from_res(s.jobs.enqueue(spec).map(|j| json!(j)))
}

fn patches_dir() -> Option<PathBuf> {
    if let Ok(env) = std::env::var("PICTURE_DISC_PATCHES") {
        let p = PathBuf::from(env.trim());
        if p.is_dir() {
            return Some(p);
        }
    }
    let opt = PathBuf::from("/opt/picture-disc/cores/patches");
    if opt.is_dir() {
        return Some(opt);
    }
    let compiled = PathBuf::from(cores::PATCHES);
    compiled.is_dir().then_some(compiled)
}

fn tests_dir_with_roms() -> Option<PathBuf> {
    if let Ok(env) = std::env::var("PICTURE_DISC_TESTS") {
        let p = PathBuf::from(env.trim());
        if p.join("roms").is_dir() {
            return Some(p);
        }
    }
    let opt = PathBuf::from("/opt/picture-disc/tests");
    if opt.join("roms").is_dir() {
        return Some(opt);
    }
    let compiled = PathBuf::from(cores::TESTS);
    compiled.join("roms").is_dir().then_some(compiled)
}

fn parse_json(body: &[u8]) -> Result<Value, Response> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(body).map_err(|e| Response::err(400, format!("Invalid JSON: {e}")))
}

fn from_res(res: Result<Value, (u16, String)>) -> Response {
    match res {
        Ok(v) => Response::json(200, &v),
        Err((code, msg)) => Response::err(code, msg),
    }
}

fn str_opt(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn check_no_flag_chars(label: &str, raw: &str) -> Result<String, String> {
    if raw.contains(['\0', '\n', '\r']) || raw.starts_with('-') {
        return Err(format!("Invalid {label}."));
    }
    Ok(raw.to_string())
}

fn resolve_existing_file(label: &str, raw: &str) -> Result<String, String> {
    check_no_flag_chars(label, raw)?;
    let p = Path::new(raw).canonicalize().map_err(|e| format!("{label} not accessible: {e}"))?;
    if !p.is_file() {
        return Err(format!("{label} is not a file."));
    }
    Ok(p.display().to_string())
}

fn resolve_existing_dir(label: &str, raw: &str) -> Result<String, String> {
    check_no_flag_chars(label, raw)?;
    let p = Path::new(raw).canonicalize().map_err(|e| format!("{label} not accessible: {e}"))?;
    if !p.is_dir() {
        return Err(format!("{label} is not a directory."));
    }
    Ok(p.display().to_string())
}

fn work_arg(args: &mut Vec<String>, work: &Path) {
    args.push("--work".into());
    args.push(work.display().to_string());
}

pub fn dispatch(s: &Studio, req: &Request, parts: &[&str]) -> Response {
    let params = parse_query(&req.query);
    let m = if req.method == "HEAD" { "GET" } else { req.method.as_str() };
    match (m, parts) {
        ("GET", ["api", "health"]) => {
            Response::json(200, &json!({ "ok": true, "read_only": s.read_only, "version": env!("CARGO_PKG_VERSION") }))
        }
        ("GET", ["api", "config"]) => handle_get_config(s),
        ("POST", ["api", "config"]) => handle_set_config(s, req),
        ("GET", ["api", "events"]) => {
            if req.method == "HEAD" {
                Response::text(200, "text/event-stream", Vec::new(), "no-cache")
            } else {
                let (rx, initial) = s.jobs.subscribe();
                Response::Sse { rx, initial }
            }
        }
        ("GET", ["api", "overview"]) | ("GET", ["api", "summary"]) => handle_overview(s),
        ("GET", ["api", "search"]) => handle_search(s, &params),
        ("GET", ["api", "review", target]) => {
            let masters = s.masters_snapshot_cached();
            from_res(curate::review_list(&s.work, target, s.by_game, &s.cache, Some(&masters), &params))
        }
        ("GET", ["api", "review", system, sha1]) => from_res(curate::game_detail(&s.work, system, sha1)),
        ("POST", ["api", "verdicts"]) => handle_save_verdicts(s, req),
        ("POST", ["api", "flags"]) => handle_save_flags(s, req),
        ("POST", ["api", "screens", "teach"]) => handle_teach_boot(s, req),
        ("GET", ["api", "verdicts", "replay"]) | ("POST", ["api", "verdicts", "replay"]) => {
            let stamp = s.verdicts_stamp();
            match curate::replay_json(&s.work) {
                Ok(v) => {
                    s.store_replay_summary(stamp, &v);
                    Response::json(200, &v)
                }
                Err(e) => Response::err(500, e),
            }
        }
        ("GET", ["api", "scan"]) => Response::json(200, &jobs::scan_view(&s.work, &s.cache, &params)),
        ("POST", ["api", "scan"]) => handle_job_scan(s, req),
        ("GET", ["api", "cost"]) => {
            let sys = params.get("system").map(String::as_str).filter(|x| !x.is_empty());
            Response::json(200, &jobs::cost_json(&s.work, sys))
        }
        ("GET", ["api", "jobs"]) => Response::json(200, &json!({ "jobs": s.jobs.list() })),
        ("POST", ["api", "jobs", "batch"]) => handle_job_batch(s, req),
        ("POST", ["api", "jobs", "capture"]) => handle_job_capture(s, req),
        ("POST", ["api", "jobs", "search"]) => handle_job_search(s, req),
        ("POST", ["api", "jobs", "search", "apply"]) => handle_job_search_apply(s, req),
        ("POST", ["api", "jobs", "more"]) => handle_job_more(s, req),
        ("POST", ["api", "jobs", id, "pause"]) => from_res(s.jobs.pause(id).map(|j| json!(j))),
        ("POST", ["api", "jobs", id, "resume"]) => from_res(s.jobs.resume(id).map(|j| json!(j))),
        ("POST", ["api", "jobs", id, "cancel"]) => from_res(s.jobs.cancel(id).map(|j| json!(j))),
        ("GET", ["api", "cores"]) => {
            let eff = s.effective();
            Response::json(200, &jobs::cores_json(&eff.cores_dir, eff.bios_dir.as_deref(), eff.allow_noncommercial))
        }
        ("POST", ["api", "cores", "build"]) => handle_cores_build(s, req),
        ("POST", ["api", "cores", "adopt"]) => handle_cores_adopt(s, req),
        ("GET", ["api", "lists"]) => Response::json(200, &jobs::lists_json(&s.work)),
        ("POST", ["api", "lists", "update"]) => handle_lists_update(s, req),
        ("POST", ["api", "lists", "tosec"]) => handle_lists_tosec(s, req),
        ("POST", ["api", "arcade", "sets"]) => handle_arcade_sets(s, req),
        ("GET", ["api", "sibling"]) => Response::json(200, &s.sibling_status_cached()),
        ("POST", ["api", "sibling", "pull"]) => handle_sibling_pull(s),
        ("GET", ["api", "publish", "diff"]) => {
            let eff = s.effective();
            let masters = s.masters_snapshot_cached();
            let unreleased = curate::unreleased_games_count(&s.work, s.by_game, &s.cache, &masters);
            Response::json(200, &sibling::publish_diff(&s.work, eff.frames_out_dir.as_deref(), &masters, unreleased, &s.cache))
        }
        ("POST", ["api", "publish", "own"]) => handle_publish_own(s, req),
        ("POST", ["api", "publish", "repo"]) => handle_publish_repo(s, req),
        ("POST", ["api", "takedown", "check"]) => handle_takedown_check(s, req),
        ("POST", ["api", "takedown", "preview"]) => handle_takedown_preview(req),
        ("POST", ["api", "merge"]) => handle_merge(s, req),
        ("GET", ["api", "formulas"]) => {
            let sys = params.get("system").map(String::as_str).filter(|x| !x.is_empty());
            Response::json(200, &play::formulas_list(&s.work, sys))
        }
        ("GET", ["api", "formulas", system, sha1]) => from_res(play::formula_detail(&s.work, system, sha1)),
        ("POST", ["api", "formulas", "export"]) => handle_formulas_export(s, req),
        ("POST", ["api", "formulas", "replay"]) => handle_formulas_replay(s, req),
        ("POST", ["api", "verify"]) => handle_verify(s, req),
        ("POST", ["api", "share", system, sha1]) => from_res(play::share_export(&s.work, system, sha1)),
        ("GET", ["api", "play"]) => Response::json(200, &json!({ "sessions": s.play.list() })),
        ("POST", ["api", "play", "start"]) => handle_play_start(s, req),
        ("POST", ["api", "play", id, "cmd"]) => handle_play_cmd(s, id, req),
        ("POST", ["api", "play", id, "verify"]) => handle_play_verify(s, id, req),
        ("POST", ["api", "play", id, "save"]) => handle_play_save(s, id, req),
        ("POST", ["api", "play", id, "close"]) => from_res(s.play.close(id)),
        ("GET", ["api", "play", id, "shot", name]) => match s.play.shot_bytes(id, name) {
            Ok(bytes) => Response::text(200, "image/png", bytes, "private, no-store"),
            Err((code, msg)) => Response::err(code, msg),
        },
        _ => Response::err(404, "No such API endpoint."),
    }
}

fn handle_get_config(s: &Studio) -> Response {
    let eff = s.effective();
    Response::json(
        200,
        &json!({
            "read_only": s.read_only,
            "by_game": s.by_game,
            "config": eff,
            "systems": systems::systems().iter().map(|sy| json!({ "id": sy.id, "name": sy.name, "core": sy.core, "liner_notes_id": systems::liner_notes_id(sy.id) })).collect::<Vec<_>>(),
        }),
    )
}

fn handle_set_config(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let _guard = s.write_lock.lock().unwrap_or_else(|e| e.into_inner());
    let eff = s.effective();
    let pinned_map = [
        ("roms_dir", eff.pinned.roms_dir),
        ("cores_dir", eff.pinned.cores_dir),
        ("bios_dir", eff.pinned.bios_dir),
        ("board_file", eff.pinned.board_file),
        ("liner_notes_url", eff.pinned.liner_notes_url),
        ("frames_out_dir", eff.pinned.frames_out_dir),
        ("masters_dir", eff.pinned.masters_dir),
        ("fonts_dir", eff.pinned.fonts_dir),
    ];
    for (key, is_pinned) in pinned_map {
        if is_pinned && body.get(key).is_some() {
            return Response::err(403, format!("{key} is pinned by CLI flags or environment variables."));
        }
    }
    let mut cfg = s.config.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let set_path = |dst: &mut Option<PathBuf>, key: &str| -> Result<(), String> {
        if let Some(val) = body.get(key) {
            if val.is_null() {
                *dst = None;
            } else if let Some(raw) = val.as_str() {
                let t = raw.trim();
                *dst = if t.is_empty() { None } else { Some(validate_path(key, Path::new(t))?) };
            } else {
                return Err(format!("{key} must be a string or null."));
            }
        }
        Ok(())
    };
    let set_bool = |dst: &mut bool, key: &str| -> Result<(), String> {
        if let Some(val) = body.get(key) {
            *dst = val.as_bool().ok_or_else(|| format!("{key} must be a boolean."))?;
        }
        Ok(())
    };
    let apply = (|| -> Result<(), String> {
        set_path(&mut cfg.roms_dir, "roms_dir")?;
        set_path(&mut cfg.cores_dir, "cores_dir")?;
        set_path(&mut cfg.bios_dir, "bios_dir")?;
        set_path(&mut cfg.board_file, "board_file")?;
        set_path(&mut cfg.frames_out_dir, "frames_out_dir")?;
        set_path(&mut cfg.masters_dir, "masters_dir")?;
        set_path(&mut cfg.fonts_dir, "fonts_dir")?;
        if let Some(val) = body.get("liner_notes_url") {
            if val.is_null() {
                cfg.liner_notes_url = None;
            } else if let Some(raw) = val.as_str() {
                let t = raw.trim();
                cfg.liner_notes_url = if t.is_empty() { None } else { Some(validate_url(t)?) };
            } else {
                return Err("liner_notes_url must be a string or null.".into());
            }
        }
        set_bool(&mut cfg.auto_sync_own, "auto_sync_own")?;
        set_bool(&mut cfg.allow_noncommercial, "allow_noncommercial")?;
        if let Some(val) = body.get("default_jobs") {
            let j = val.as_u64().ok_or_else(|| "default_jobs must be a positive integer.".to_string())?;
            cfg.default_jobs = j as usize;
        }
        if let Some(val) = body.get("default_pace") {
            let p = val.as_f64().ok_or_else(|| "default_pace must be a number.".to_string())?;
            cfg.default_pace = p;
        }
        set_bool(&mut cfg.setup_done, "setup_done")?;
        cfg.save(&s.work)
    })();
    if let Err(e) = apply {
        return Response::err(400, e);
    }
    *s.config.lock().unwrap_or_else(|e| e.into_inner()) = cfg;
    s.invalidate_sibling();
    s.invalidate_masters();
    handle_get_config(s)
}

fn handle_overview(s: &Studio) -> Response {
    let eff = s.effective();
    let masters = s.masters_snapshot_cached();
    let hashes_by_sys = s.hashes_by_sys_cached();
    match curate::overview_json(&s.work, eff.board_file.as_deref(), s.by_game, &s.cache, Some(&masters), &hashes_by_sys) {
        Ok(mut v) => {
            v["replay_summary"] = s.cached_replay_summary().unwrap_or(Value::Null);
            v["read_only"] = json!(s.read_only);
            v["setup_done"] = json!(eff.setup_done || eff.roms_dir.is_some());
            v["jobs_active"] = json!(s.jobs.list().iter().filter(|j| matches!(j.state.as_str(), "queued" | "running" | "paused")).count());
            Response::json(200, &v)
        }
        Err(e) => Response::err(500, e),
    }
}

fn handle_search(s: &Studio, params: &HashMap<String, String>) -> Response {
    let q = params.get("q").map(|x| x.trim().to_ascii_lowercase()).unwrap_or_default();
    if q.is_empty() {
        return Response::json(200, &json!({ "games": [], "systems": [] }));
    }
    let sys_hits: Vec<Value> = systems::systems()
        .iter()
        .filter(|sy| sy.id.contains(&q) || sy.name.to_ascii_lowercase().contains(&q) || sy.core.to_ascii_lowercase().contains(&q))
        .take(8)
        .map(|sy| json!({ "id": sy.id, "name": sy.name, "core": sy.core }))
        .collect();
    let mut game_hits = Vec::new();
    let v = s.cache.verdicts(&s.work).ok();
    if let Ok(rd) = std::fs::read_dir(s.work.join("takes")) {
        for e in rd.flatten() {
            if game_hits.len() >= 25 {
                break;
            }
            let Some(sys) = e.file_name().to_str().map(String::from) else { continue };
            if !e.path().is_dir() || !curate::known_system(&sys) {
                continue;
            }
            let (reps, _) = s.cache.reports(&s.work, &sys);
            for r in reps.iter() {
                if game_hits.len() >= 25 {
                    break;
                }
                if r.name.to_ascii_lowercase().contains(&q) || r.sha1.contains(&q) {
                    let marked = v.as_ref().and_then(|vs| vs.by_sys.get(&sys)).and_then(|m| m.get(&r.sha1)).is_some();
                    game_hits.push(json!({ "system": sys, "sha1": r.sha1, "name": r.name, "marked": marked }));
                }
            }
        }
    }
    Response::json(200, &json!({ "systems": sys_hits, "games": game_hits }))
}

fn handle_save_verdicts(s: &Studio, req: &Request) -> Response {
    let parsed: curate::VerdictsRequest = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, format!("Invalid JSON: {e}")),
    };
    let out = {
        let _guard = s.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        curate::save_verdicts(&s.work, parsed)
    };
    match out {
        Ok(v) => {
            s.invalidate_replay();
            let eff = s.effective();
            if eff.auto_sync_own {
                if let Some(dir) = eff.frames_out_dir {
                    let mut args = vec!["publish".into(), "--own".into(), "--out".into(), dir.display().to_string()];
                    work_arg(&mut args, &s.work);
                    let spec = jobs::JobSpec {
                        queue_key: "publish_own".into(),
                        kind: "publish_own".into(),
                        label: "Auto-sync Liner Notes (--own)".into(),
                        args,
                        env_vars: s.env_for_child(),
                        temp_cleanup: Vec::new(),
                    };
                    let _ = s.jobs.enqueue_coalesced(spec);
                }
            }
            Response::json(200, &v)
        }
        Err((code, msg)) => Response::err(code, msg),
    }
}

fn handle_save_flags(s: &Studio, req: &Request) -> Response {
    let parsed: curate::FlagsRequest = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, format!("Invalid JSON: {e}")),
    };
    let out = {
        let _guard = s.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        curate::save_flags(&s.work, parsed)
    };
    from_res(out)
}

fn handle_teach_boot(s: &Studio, req: &Request) -> Response {
    let parsed: curate::TeachBootRequest = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => return Response::err(400, format!("Invalid JSON: {e}")),
    };
    let out = {
        let _guard = s.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        curate::teach_boot_screen(&s.work, parsed)
    };
    match out {
        Ok(v) => {
            s.invalidate_replay();
            Response::json(200, &v)
        }
        Err((code, msg)) => Response::err(code, msg),
    }
}

fn handle_job_scan(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let eff = s.effective();
    let Some(roms) = eff.roms_dir else {
        return Response::err(400, "ROM library folder (roms_dir) is not configured.");
    };
    let mut args = vec!["scan".into(), roms.display().to_string()];
    let mut label = "Scan library".to_string();
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys.clone()]);
        label = format!("Scan {sys}");
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "scan", &label, args, Vec::new())
}

fn handle_job_batch(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let eff = s.effective();
    let Some(roms) = eff.roms_dir else {
        return Response::err(400, "ROM library folder (roms_dir) is not configured.");
    };
    let mut args = vec!["batch".into(), roms.display().to_string()];
    let mut label = "Batch capture".to_string();
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys.clone()]);
        label = format!("Batch: {sys}");
    }
    if body.get("by_game").and_then(Value::as_bool).unwrap_or(true) {
        args.push("--by-game".into());
    }
    let jobs_n = body.get("jobs").and_then(Value::as_u64).map_or(eff.default_jobs, |n| n as usize).clamp(1, 32);
    let pace = body.get("pace").and_then(Value::as_f64).unwrap_or(eff.default_pace).clamp(0.0, 10.0);
    args.extend([
        "--jobs".into(),
        jobs_n.to_string(),
        "--pace".into(),
        pace.to_string(),
        "--cores".into(),
        eff.cores_dir.display().to_string(),
    ]);
    if let Some(limit) = body.get("limit").and_then(Value::as_u64).filter(|&n| n > 0) {
        args.extend(["--limit".into(), limit.to_string()]);
    }
    if let Some(secs) = body.get("seconds").and_then(Value::as_f64).filter(|&f| f.is_finite() && f > 0.0) {
        args.extend(["--seconds".into(), secs.to_string()]);
    }
    if let Some(core) = str_opt(&body, "core") {
        if let Err(e) = crate::cli::alternate(Some(&core), str_opt(&body, "system").as_deref()) {
            return Response::err(400, e);
        }
        args.extend(["--core".into(), core]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "batch", &label, args, Vec::new())
}

fn handle_job_capture(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let eff = s.effective();
    let Some(roms_root) = eff.roms_dir else {
        return Response::err(400, "ROM library folder (roms_dir) is not configured.");
    };
    let target = if let Some(sha1) = str_opt(&body, "sha1") {
        if !curate::is_sha1(&sha1) {
            return Response::err(400, "Invalid sha1.");
        }
        let hashes = crate::library::Hashes::new(&s.work);
        let Some(p) = hashes.sha1(&sha1.to_ascii_lowercase()).into_iter().find(|p| Path::new(p).is_file()) else {
            return Response::err(404, "ROM path not found for that SHA-1.");
        };
        PathBuf::from(p)
    } else if let Some(raw_path) = str_opt(&body, "path") {
        PathBuf::from(raw_path)
    } else {
        return Response::err(400, "Provide path or sha1.");
    };
    let safe_path = match jobs::contained_in(&roms_root, &target) {
        Ok(p) => p,
        Err(e) => return Response::err(403, e),
    };
    let mut args = vec!["capture".into(), safe_path.display().to_string(), "--cores".into(), eff.cores_dir.display().to_string()];
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys]);
    }
    if body.get("walk").and_then(Value::as_bool).unwrap_or(false) {
        args.push("--walk".into());
    }
    if body.get("share").and_then(Value::as_bool).unwrap_or(false) {
        args.push("--share".into());
    }
    if let Some(secs) = body.get("seconds").and_then(Value::as_f64).filter(|&f| f.is_finite() && f > 0.0) {
        args.extend(["--seconds".into(), secs.to_string()]);
    }
    work_arg(&mut args, &s.work);
    let fname = safe_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    enqueue_job(s, "work", "capture", &format!("Capture: {fname}"), args, Vec::new())
}

fn handle_job_search(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(sys) = str_opt(&body, "system") else { return Response::err(400, "system is required.") };
    if !curate::known_system(&sys) {
        return Response::err(400, format!("Unknown system: {sys}"));
    }
    let eff = s.effective();
    let stage = s.work.join("search-stage").join(&sys);
    let jobs_n = body.get("jobs").and_then(Value::as_u64).map_or(eff.default_jobs, |n| n as usize).clamp(1, 32);
    let mut args = vec![
        "search".into(),
        "--system".into(),
        sys.clone(),
        "--out".into(),
        stage.display().to_string(),
        "--cores".into(),
        eff.cores_dir.display().to_string(),
        "--jobs".into(),
        jobs_n.to_string(),
    ];
    let mut cleanup = Vec::new();
    if let Some(only_arr) = body.get("sha1s").and_then(Value::as_array) {
        let valid: Vec<&str> = only_arr.iter().filter_map(Value::as_str).filter(|h| curate::is_sha1(h)).collect();
        if !valid.is_empty() {
            let tmp_dir = s.work.join("tmp");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let tmp_file = tmp_dir.join(format!("search-only-{sys}-{}.txt", temp_stamp()));
            if std::fs::write(&tmp_file, valid.join("\n") + "\n").is_ok() {
                args.extend(["--only".into(), tmp_file.display().to_string()]);
                cleanup.push(tmp_file);
            }
        }
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "search", &format!("Search variants: {sys}"), args, cleanup)
}

fn handle_job_search_apply(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(sys) = str_opt(&body, "system") else { return Response::err(400, "system is required.") };
    if !curate::known_system(&sys) {
        return Response::err(400, format!("Unknown system: {sys}"));
    }
    let stage = s.work.join("search-stage").join(&sys);
    let mut args = vec!["search".into(), "--system".into(), sys.clone(), "--out".into(), stage.display().to_string(), "--apply".into()];
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "search_apply", &format!("Apply search: {sys}"), args, Vec::new())
}

fn handle_job_more(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(sys) = str_opt(&body, "system") else { return Response::err(400, "system is required.") };
    if !curate::known_system(&sys) {
        return Response::err(400, format!("Unknown system: {sys}"));
    }
    let eff = s.effective();
    let stage = s.work.join("more-stage").join(&sys);
    let jobs_n = body.get("jobs").and_then(Value::as_u64).map_or(eff.default_jobs, |n| n as usize).clamp(1, 32);
    let want = body.get("want").and_then(Value::as_u64).unwrap_or(crate::more::DEFAULT_WANT as u64).clamp(1, 8);
    let mut args = vec![
        "dev".into(),
        "more".into(),
        "--system".into(),
        sys.clone(),
        "--out".into(),
        stage.display().to_string(),
        "--cores".into(),
        eff.cores_dir.display().to_string(),
        "--jobs".into(),
        jobs_n.to_string(),
        "--want".into(),
        want.to_string(),
    ];
    if body.get("reviewed").and_then(Value::as_bool).unwrap_or(false) {
        args.push("--reviewed".into());
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "more", &format!("Top up short: {sys}"), args, Vec::new())
}

fn handle_cores_build(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let eff = s.effective();
    let pins = cores::pins();
    let names: Vec<String> = body
        .get("cores")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    if names.is_empty() {
        return Response::err(400, "Provide at least one core name.");
    }
    let ack = body.get("acknowledge_noncommercial").and_then(Value::as_bool).unwrap_or(false);
    for n in &names {
        if n == cores::CWSDPMI {
            continue;
        }
        let Some(pin) = pins.get(n) else {
            return Response::err(400, format!("Unknown core: {n}"));
        };
        let lic = pin.table.get("licence").and_then(toml::Value::as_str).unwrap_or("");
        if lic.contains("noncommercial") && !eff.allow_noncommercial && !ack {
            return Response::err(403, format!("Core {n} is non-commercial; enable allow_noncommercial or acknowledge explicitly."));
        }
    }
    let mut args = vec!["cores".into(), "build".into()];
    args.extend(names.iter().cloned());
    args.extend(["--out".into(), eff.cores_dir.display().to_string()]);
    let jobs_n = body.get("jobs").and_then(Value::as_u64).map_or(eff.default_jobs, |n| n as usize).clamp(1, 16);
    args.extend(["--jobs".into(), jobs_n.to_string()]);
    if let Some(pd) = patches_dir() {
        args.extend(["--patches".into(), pd.display().to_string()]);
    }
    if let Some(td) = tests_dir_with_roms() {
        args.extend(["--tests".into(), td.display().to_string()]);
    } else {
        args.push("--untuned".into());
    }
    enqueue_job(s, "cores", "cores_build", &format!("Build cores: {}", names.join(", ")), args, Vec::new())
}

fn handle_cores_adopt(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (Some(name), Some(file), Some(licence)) = (str_opt(&body, "name"), str_opt(&body, "file"), str_opt(&body, "licence")) else {
        return Response::err(400, "name, file, and licence are required.");
    };
    if !cores::pins().contains_key(&name) {
        return Response::err(400, format!("Unknown core: {name}"));
    }
    let file = match resolve_existing_file("core file", &file) {
        Ok(p) => p,
        Err(e) => return Response::err(400, e),
    };
    let licence = match check_no_flag_chars("licence", &licence) {
        Ok(l) => l,
        Err(e) => return Response::err(400, e),
    };
    let eff = s.effective();
    let mut args = vec![
        "cores".into(),
        "adopt".into(),
        name.clone(),
        file,
        "--licence".into(),
        licence,
        "--out".into(),
        eff.cores_dir.display().to_string(),
    ];
    if let Some(pd) = patches_dir() {
        args.extend(["--patches".into(), pd.display().to_string()]);
    }
    enqueue_job(s, "cores", "cores_adopt", &format!("Adopt core: {name}"), args, Vec::new())
}

fn handle_lists_update(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let mut args = vec!["lists".into(), "update".into()];
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "lists_update", "Update libretro DATs", args, Vec::new())
}

fn handle_lists_tosec(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(dir) = str_opt(&body, "dir") else { return Response::err(400, "dir is required.") };
    let dir = match resolve_existing_dir("TOSEC folder", &dir) {
        Ok(d) => d,
        Err(e) => return Response::err(400, e),
    };
    let mut args = vec!["lists".into(), "tosec".into(), dir];
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "lists_tosec", "Import TOSEC DAT pack", args, Vec::new())
}

fn handle_arcade_sets(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let raw_folders: Vec<String> = body
        .get("folders")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect())
        .unwrap_or_default();
    let Some(out) = str_opt(&body, "out") else { return Response::err(400, "out folder is required.") };
    if raw_folders.is_empty() {
        return Response::err(400, "Provide at least one source romset folder.");
    }
    let mut folders = Vec::with_capacity(raw_folders.len());
    for f in &raw_folders {
        match resolve_existing_dir("romset folder", f) {
            Ok(p) => folders.push(p),
            Err(e) => return Response::err(400, e),
        }
    }
    let out = match check_no_flag_chars("out folder", &out) {
        Ok(o) => o,
        Err(e) => return Response::err(400, e),
    };
    let eff = s.effective();
    let mut args = vec!["arcade".into(), "sets".into()];
    args.extend(folders);
    args.extend(["--out".into(), out]);
    if let Some(bios) = eff.bios_dir {
        args.extend(["--roms".into(), bios.display().to_string()]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "arcade", "arcade_sets", "Rebuild MAME arcade sets", args, Vec::new())
}

fn handle_sibling_pull(s: &Studio) -> Response {
    let eff = s.effective();
    let Some(url) = eff.liner_notes_url else {
        return Response::err(400, "liner_notes_url is not configured.");
    };
    match sibling::pull_games_from_liner_notes(&s.work, &url, &s.write_lock) {
        Ok(v) => {
            s.invalidate_sibling();
            Response::json(200, &v)
        }
        Err(e) => Response::err(502, e),
    }
}

fn handle_publish_own(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let eff = s.effective();
    let Some(out) = eff.frames_out_dir else {
        return Response::err(400, "frames_out_dir is not configured.");
    };
    if let Some(requested) = str_opt(&body, "out") {
        let same = match (Path::new(&requested).canonicalize(), out.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => Path::new(&requested) == out,
        };
        if !same {
            return Response::err(403, "publish --own only writes to the configured frames_out_dir.");
        }
    }
    let mut args = vec!["publish".into(), "--own".into(), "--out".into(), out.display().to_string()];
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "publish_own", "publish_own", "Sync to Liner Notes (--own)", args, Vec::new())
}

fn handle_publish_repo(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let eff = s.effective();
    let Some(repo) = eff.masters_dir else {
        return Response::err(400, "masters_dir is not configured.");
    };
    let mut args = vec!["publish".into(), "--repo".into(), repo.display().to_string()];
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "publish_repo", "publish_repo", "Publish to masters", args, Vec::new())
}

fn handle_takedown_check(s: &Studio, _req: &Request) -> Response {
    let eff = s.effective();
    let Some(repo) = eff.masters_dir else {
        return Response::err(400, "masters_dir is not configured.");
    };
    match sibling::takedown_check(&repo) {
        Ok(v) => Response::json(200, &v),
        Err(e) => Response::err(500, e),
    }
}

fn handle_takedown_preview(req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (Some(sys), Some(game), Some(rref)) = (str_opt(&body, "system"), str_opt(&body, "game"), str_opt(&body, "ref")) else {
        return Response::err(400, "system, game, and ref are required.");
    };
    let why = str_opt(&body, "why").unwrap_or_default();
    match sibling::takedown_preview(&sys, &game, &rref, &why) {
        Ok(v) => Response::json(200, &v),
        Err(e) => Response::err(500, e),
    }
}

fn handle_merge(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let raw_from: Vec<String> = body
        .get("from")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect())
        .unwrap_or_default();
    if raw_from.is_empty() {
        return Response::err(400, "Provide at least one source work folder.");
    }
    let mut from = Vec::with_capacity(raw_from.len());
    for f in &raw_from {
        match resolve_existing_dir("source work folder", f) {
            Ok(p) => from.push(p),
            Err(e) => return Response::err(400, e),
        }
    }
    let mut args = vec!["merge".into()];
    args.extend(from);
    args.extend(["--into".into(), s.work.display().to_string()]);
    enqueue_job(s, "work", "merge", "Merge work folders", args, Vec::new())
}

fn handle_formulas_export(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let mut args = vec!["formulas".into(), "export".into()];
    if let Some(sys) = str_opt(&body, "system") {
        if !curate::known_system(&sys) {
            return Response::err(400, format!("Unknown system: {sys}"));
        }
        args.extend(["--system".into(), sys]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "formulas_export", "Export capture formulas", args, Vec::new())
}

fn handle_formulas_replay(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(sys) = str_opt(&body, "system") else { return Response::err(400, "system is required.") };
    if !curate::known_system(&sys) {
        return Response::err(400, format!("Unknown system: {sys}"));
    }
    let eff = s.effective();
    let out = s.work.join("replay-stage").join(&sys);
    let jobs_n = body.get("jobs").and_then(Value::as_u64).map_or(eff.default_jobs, |n| n as usize).clamp(1, 32);
    let mut args = vec![
        "formulas".into(),
        "replay".into(),
        "--system".into(),
        sys.clone(),
        "--out".into(),
        out.display().to_string(),
        "--cores".into(),
        eff.cores_dir.display().to_string(),
        "--jobs".into(),
        jobs_n.to_string(),
    ];
    if let Some(every) = body.get("every").and_then(Value::as_u64).filter(|&n| n >= 1) {
        args.extend(["--every".into(), every.to_string()]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "formulas_replay", &format!("Replay formulas: {sys}"), args, Vec::new())
}

fn handle_verify(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (Some(by), Some(text)) = (str_opt(&body, "by"), str_opt(&body, "submission")) else {
        return Response::err(400, "by (GitHub login) and submission text are required.");
    };
    if !verify::is_login(&by) {
        return Response::err(400, "Invalid contributor login.");
    }
    let rref = match str_opt(&body, "ref") {
        Some(r) => match check_no_flag_chars("ref", &r) {
            Ok(ok) => Some(ok),
            Err(e) => return Response::err(400, e),
        },
        None => None,
    };
    let eff = s.effective();
    let tmp_dir = s.work.join("tmp");
    if let Err(e) = std::fs::create_dir_all(&tmp_dir) {
        return Response::err(500, e.to_string());
    }
    let tmp_file = tmp_dir.join(format!("verify-{}.json", temp_stamp()));
    if let Err(e) = std::fs::write(&tmp_file, text) {
        return Response::err(500, e.to_string());
    }
    let mut args = vec![
        "verify".into(),
        tmp_file.display().to_string(),
        "--by".into(),
        by.clone(),
        "--cores".into(),
        eff.cores_dir.display().to_string(),
    ];
    if let Some(r) = rref {
        args.extend(["--ref".into(), r]);
    }
    work_arg(&mut args, &s.work);
    enqueue_job(s, "work", "verify", &format!("Verify submission by @{by}"), args, vec![tmp_file])
}

fn handle_play_start(s: &Studio, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (Some(sys), Some(sha1)) = (str_opt(&body, "system"), str_opt(&body, "sha1")) else {
        return Response::err(400, "system and sha1 are required.");
    };
    let eff = s.effective();
    from_res(s.play.start(&s.work, &eff.cores_dir, &s.env_for_child(), &sys, &sha1))
}

fn handle_play_cmd(s: &Studio, id: &str, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(cmd) = str_opt(&body, "cmd") else { return Response::err(400, "cmd is required.") };
    from_res(s.play.command(id, &cmd))
}

fn handle_play_verify(s: &Studio, id: &str, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let script = body.get("script").cloned().unwrap_or_else(|| json!({}));
    let eff = s.effective();
    from_res(s.play.verify_script(&s.work, &eff.cores_dir, &s.env_for_child(), id, &script))
}

fn handle_play_save(s: &Studio, id: &str, req: &Request) -> Response {
    let body = match parse_json(&req.body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (Some(sys), Some(sha1)) = (str_opt(&body, "system"), str_opt(&body, "sha1")) else {
        return Response::err(400, "system and sha1 are required.");
    };
    if let Err((code, msg)) = s.play.validate_session(id, &sys, &sha1) {
        return Response::err(code, msg);
    }
    let script = body.get("script").cloned().unwrap_or_else(|| json!({}));
    let recapture = body.get("recapture").and_then(Value::as_bool).unwrap_or(false);
    let saved = {
        let _guard = s.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        play::save_script(&s.work, &sys, &sha1, &script)
    };
    let path = match saved {
        Ok(p) => p,
        Err((code, msg)) => return Response::err(code, msg),
    };
    let mut job_val = Value::Null;
    let mut job_error = Value::Null;
    if recapture {
        let eff = s.effective();
        if let Some(rom) =
            crate::library::Hashes::new(&s.work).sha1(&sha1.to_ascii_lowercase()).into_iter().find(|p| Path::new(p).is_file())
        {
            let mut args = vec![
                "capture".into(),
                rom,
                "--system".into(),
                sys.clone(),
                "--cores".into(),
                eff.cores_dir.display().to_string(),
                "--script".into(),
                path.display().to_string(),
            ];
            work_arg(&mut args, &s.work);
            let spec = jobs::JobSpec {
                queue_key: "work".into(),
                kind: "capture".into(),
                label: format!("Recapture script: {sys}"),
                args,
                env_vars: s.env_for_child(),
                temp_cleanup: Vec::new(),
            };
            match s.jobs.enqueue_coalesced(spec) {
                Ok(j) => job_val = json!(j),
                Err((_, msg)) => job_error = json!(msg),
            }
        } else {
            job_error = json!("No local ROM path found for that SHA-1 in hashes.jsonl.");
        }
    }
    Response::json(200, &json!({ "ok": true, "path": path.display().to_string(), "job": job_val, "job_error": job_error }))
}
