//! Integration tests for Picture Disc Studio (`picture-disc serve`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use disc::serve::config::Overrides;
use disc::serve::http::Request;
use disc::serve::Studio;
use serde_json::{json, Value};

const SHA_A: &str = "1111111111111111111111111111111111111111";
const SHA_B: &str = "2222222222222222222222222222222222222222";
const TINY_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12,
    73, 68, 65, 84, 8, 215, 99, 248, 207, 192, 0, 0, 3, 1, 1, 0, 24, 221, 141, 176, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

static SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> TempDir {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("pd-serve-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn seed_work(work: &Path, roms: Option<&Path>, frames_out: Option<&Path>) {
    let take_dir = work.join("takes/nes").join(&SHA_A[..2]);
    let frame_dir = work.join("frames/nes").join(SHA_A);
    std::fs::create_dir_all(&take_dir).unwrap();
    std::fs::create_dir_all(&frame_dir).unwrap();
    std::fs::write(frame_dir.join("title1.png"), TINY_PNG).unwrap();
    std::fs::write(frame_dir.join("play1.png"), TINY_PNG).unwrap();
    std::fs::write(frame_dir.join("boot1.png"), TINY_PNG).unwrap();

    let report = json!({
        "ok": true,
        "system": "nes",
        "sha1": SHA_A,
        "name": "Example Game (USA).nes",
        "av": { "width": 256, "height": 240, "fps": 60 },
        "takes": [
            { "kind": "title", "take": "title1", "frame": 120, "rank": 1, "line": "walk", "score": 0.9 },
            { "kind": "snap", "take": "play1", "frame": 600, "rank": 1, "line": "play", "score": 0.8 },
            { "kind": "snap", "take": "play2", "frame": 700, "rank": 2, "line": "play", "score": 0.7 },
            { "kind": "snap", "take": "play3", "frame": 800, "rank": 3, "line": "play", "score": 0.6 },
            { "kind": "snap", "take": "play4", "frame": 900, "rank": 4, "line": "play", "score": 0.5 },
            { "kind": "snap", "take": "play5", "frame": 1000, "rank": 5, "line": "play", "score": 0.4 },
            { "kind": "snap", "take": "play6", "frame": 1100, "rank": 6, "line": "play", "score": 0.3 }
        ],
        "rejects": [
            { "kind": "title", "take": "boot1", "frame": 30, "reason": "boot", "facts": { "screen": "012".repeat(16 * 12) } }
        ]
    });
    std::fs::write(take_dir.join(format!("{SHA_A}.json")), report.to_string()).unwrap();

    std::fs::create_dir_all(work.join("formulas/nes")).unwrap();
    let formula = json!({
        "formula": 1,
        "system": "nes",
        "sha1": SHA_A,
        "day": "2026-12-28",
        "runs": [{
            "found": "walk",
            "core": "fceumm",
            "script": { "options": {}, "inputs": [] },
            "takes": [{ "kind": "title", "take": "title1", "frame": 120 }]
        }]
    });
    std::fs::write(work.join(format!("formulas/nes/{SHA_A}.json")), formula.to_string()).unwrap();

    std::fs::write(
        work.join("runs.tsv"),
        "# Picture Disc runs, format 1: at, system, sha1, result, tries, cpu, wall, peak_mb, read, wrote, takes, rejects, recipe\n\
         2026-12-28T00:00:00\tnes\t1111111111111111111111111111111111111111\tok\t1\t2.5\t3.0\t48.0\t4\t128\t2\t1\trec1\n",
    )
    .unwrap();

    if let Some(rd) = roms {
        let rom_file = rd.join("Example Game (USA).nes");
        std::fs::write(&rom_file, b"NES\x1a").unwrap();
        let line = json!({
            "path": rom_file.display().to_string(),
            "size": 4,
            "mtime": 1,
            "want": "nes",
            "sha1": SHA_A,
            "system": "nes",
            "headerless": null,
            "bytes": 4,
            "error": null,
            "programs": null,
            "keyed": 0
        });
        std::fs::write(work.join("hashes.jsonl"), format!("{line}\n")).unwrap();
    }

    if let Some(fo) = frames_out {
        std::fs::create_dir_all(fo).unwrap();
        std::fs::write(fo.join("index.tsv"), "# header\nnes\t2222222222222222222222222222222222222222\ttitle\t120\tfceumm\told1\n")
            .unwrap();
        std::fs::write(fo.join("NOT-FOR-UPLOAD"), "own\n").unwrap();
    }
}

fn parse_body(resp: &disc::serve::http::Response) -> Value {
    serde_json::from_slice(resp.body_bytes()).expect("json body")
}

#[test]
fn read_only_mode_refuses_all_writes_with_405() {
    let dir = TempDir::new("ro");
    seed_work(dir.path(), None, None);
    let st = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, true, Overrides::default()).unwrap();

    assert_eq!(st.handle_request(&Request::get("/api/health", "127.0.0.1:8450")).status(), 200);
    assert_eq!(st.handle_request(&Request::get("/api/overview", "127.0.0.1:8450")).status(), 200);

    for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
        for ep in [
            "/api/config",
            "/api/verdicts",
            "/api/flags",
            "/api/screens/teach",
            "/api/scan",
            "/api/jobs/batch",
            "/api/jobs/capture",
            "/api/publish/own",
            "/api/play/start",
        ] {
            let mut req = Request::post(ep, "127.0.0.1:8450", b"{}".to_vec());
            req.method = method.into();
            let r = st.handle_request(&req);
            assert_eq!(r.status(), 405, "expected 405 on {method} {ep}");
        }
    }
    let mut head = Request::get("/api/health", "127.0.0.1:8450");
    head.method = "HEAD".into();
    assert_eq!(st.handle_request(&head).status(), 200);
}

#[test]
fn host_origin_and_csrf_guards() {
    let dir = TempDir::new("csrf");
    seed_work(dir.path(), None, None);
    let st =
        Studio::new(dir.path().to_path_buf(), vec!["disc.example:80".into(), "127.0.0.1:8450".into()], true, false, Overrides::default())
            .unwrap();

    // Default :80 normalization accepts bare host.
    assert_eq!(st.handle_request(&Request::get("/api/health", "disc.example")).status(), 200);
    // Disallowed host rejected with 403.
    assert_eq!(st.handle_request(&Request::get("/api/health", "evil.example")).status(), 403);

    // Missing X-Picture-Disc header.
    let mut r = Request::post("/api/config", "127.0.0.1:8450", b"{}".to_vec());
    r.x_picture_disc.clear();
    assert_eq!(st.handle_request(&r).status(), 403);

    // Cross-origin Origin header.
    let mut r = Request::post("/api/config", "127.0.0.1:8450", b"{}".to_vec());
    r.origin = "https://evil.example".into();
    assert_eq!(st.handle_request(&r).status(), 403);

    // Cross-site Sec-Fetch-Site header.
    let mut r = Request::post("/api/config", "127.0.0.1:8450", b"{}".to_vec());
    r.sec_fetch_site = "cross-site".into();
    assert_eq!(st.handle_request(&r).status(), 403);

    // Valid same-origin write passes CSRF checks.
    let r = Request::post("/api/config", "127.0.0.1:8450", br#"{"default_jobs":6}"#.to_vec());
    assert_eq!(st.handle_request(&r).status(), 200);

    // Control characters rejected so studio.toml stays valid TOML.
    let bad_cfg = Request::post("/api/config", "127.0.0.1:8450", br#"{"bios_dir":"/a\u0001b"}"#.to_vec());
    assert_eq!(st.handle_request(&bad_cfg).status(), 400);
    // Wrong JSON type rejected with 400.
    let bad_type = Request::post("/api/config", "127.0.0.1:8450", br#"{"default_jobs":"six"}"#.to_vec());
    assert_eq!(st.handle_request(&bad_type).status(), 400);
    assert!(disc::serve::config::StudioConfig::load(dir.path()).is_ok());

    // Attempting to modify a pinned field returns 403.
    let ov = Overrides { roms_dir: Some(dir.path().to_path_buf()), ..Overrides::default() };
    let st_pin = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, false, ov).unwrap();
    let pin_write = Request::post("/api/config", "127.0.0.1:8450", br#"{"roms_dir":"/tmp"}"#.to_vec());
    assert_eq!(st_pin.handle_request(&pin_write).status(), 403);
}

#[test]
fn curate_roundtrip_writes_verdicts_flags_and_boot_screen() {
    let dir = TempDir::new("curate");
    seed_work(dir.path(), None, None);
    let st = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, false, Overrides::default()).unwrap();

    let rev = st.handle_request(&Request::get("/api/review/nes?list=unchecked", "127.0.0.1:8450"));
    assert_eq!(rev.status(), 200);
    let body = parse_body(&rev);
    assert_eq!(body["games"].as_array().unwrap().len(), 1);
    assert_eq!(body["games"][0]["sha1"], SHA_A);

    let save_v = json!({
        "system": "nes",
        "sha1": SHA_A,
        "title": [{ "take": "title1" }],
        "snap": [
            { "take": "play1", "more": true },
            { "take": "play2" },
            { "take": "play3" },
            { "take": "play4" }
        ],
        "bad": [{ "kind": "title", "take": "boot1", "reason": "boot" }]
    });
    let r = st.handle_request(&Request::post("/api/verdicts", "127.0.0.1:8450", save_v.to_string().into_bytes()));
    assert_eq!(r.status(), 200, "{}", String::from_utf8_lossy(r.body_bytes()));
    let vtxt = std::fs::read_to_string(dir.path().join("verdicts.tsv")).unwrap();
    // Unselected kept gameplay takes (play5, play6) must be marked bad so Done finishes the game.
    assert!(vtxt.contains("play5\tbad"), "{vtxt}");
    assert!(vtxt.contains("play6\tbad"), "{vtxt}");
    let after_pending = parse_body(&st.handle_request(&Request::get("/api/review/nes?list=pending", "127.0.0.1:8450")));
    assert_eq!(after_pending["counts"]["unchecked"], 0);
    assert_eq!(after_pending["counts"]["pending"], 1);

    // Re-saving without boot1 in bad preserves prior bad reason.
    let save_v2 = json!({
        "system": "nes",
        "sha1": SHA_A,
        "title": [{ "take": "title1" }],
        "snap": [{ "take": "play1" }, { "take": "play2" }, { "take": "play3" }, { "take": "play4" }]
    });
    assert_eq!(st.handle_request(&Request::post("/api/verdicts", "127.0.0.1:8450", save_v2.to_string().into_bytes())).status(), 200);
    let vtxt2 = std::fs::read_to_string(dir.path().join("verdicts.tsv")).unwrap();
    assert!(vtxt2.contains("boot1\tbad\tboot"), "{vtxt2}");
    let after_fin = parse_body(&st.handle_request(&Request::get("/api/review/nes?list=finished", "127.0.0.1:8450")));
    assert_eq!(after_fin["counts"]["finished"], 1);

    let flags = json!({
        "system": "nes",
        "sha1": SHA_A,
        "adult": true,
        "rotate": 90,
        "complete": { "enabled": true, "snaps": 1, "why": "single screen" },
        "reason": { "code": "protection", "why": "needs bypass" }
    });
    let fr = st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", flags.to_string().into_bytes()));
    assert_eq!(fr.status(), 200, "{}", String::from_utf8_lossy(fr.body_bytes()));
    assert!(dir.path().join("adult.tsv").is_file());
    assert!(dir.path().join("rotate.tsv").is_file());
    assert!(dir.path().join("complete.tsv").is_file());
    assert!(dir.path().join("reasons.tsv").is_file());

    // Ensure a subsequent flag update on another dump preserves existing complete/reasons rows.
    let flags_b = json!({
        "system": "nes",
        "sha1": SHA_B,
        "complete": { "enabled": true, "snaps": 2, "why": "two screens" },
        "reason": { "code": "broken", "why": "bad crc" }
    });
    let fr_b = st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", flags_b.to_string().into_bytes()));
    assert_eq!(fr_b.status(), 200, "{}", String::from_utf8_lossy(fr_b.body_bytes()));
    let comp_txt = std::fs::read_to_string(dir.path().join("complete.tsv")).unwrap();
    assert!(comp_txt.contains(SHA_A) && comp_txt.contains(SHA_B), "{comp_txt}");
    let reas_txt = std::fs::read_to_string(dir.path().join("reasons.tsv")).unwrap();
    assert!(reas_txt.contains(SHA_A) && reas_txt.contains(SHA_B), "{reas_txt}");

    // Partial flag validation failure must not mutate adult.tsv.
    let bad_flags = json!({ "system": "nes", "sha1": SHA_B, "adult": true, "rotate": 45 });
    assert_eq!(st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", bad_flags.to_string().into_bytes())).status(), 400);
    let adult_txt = std::fs::read_to_string(dir.path().join("adult.tsv")).unwrap();
    assert!(!adult_txt.contains(SHA_B), "{adult_txt}");

    // Explicit `"reason": null` must remove the row from reasons.tsv.
    let clear_r = json!({ "system": "nes", "sha1": SHA_A, "reason": null });
    assert_eq!(st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", clear_r.to_string().into_bytes())).status(), 200);
    let reas_after = std::fs::read_to_string(dir.path().join("reasons.tsv")).unwrap();
    assert!(!reas_after.contains(SHA_A) && reas_after.contains(SHA_B), "{reas_after}");

    let teach = json!({ "system": "nes", "sha1": SHA_A, "take": "boot1" });
    let tr = st.handle_request(&Request::post("/api/screens/teach", "127.0.0.1:8450", teach.to_string().into_bytes()));
    assert_eq!(tr.status(), 200, "{}", String::from_utf8_lossy(tr.body_bytes()));
    assert!(dir.path().join("screens/nes.tsv").is_file());
    let tr2 = st.handle_request(&Request::post("/api/screens/teach", "127.0.0.1:8450", teach.to_string().into_bytes()));
    assert_eq!(parse_body(&tr2)["already_known"], true);

    let rep = st.handle_request(&Request::get("/api/verdicts/replay", "127.0.0.1:8450"));
    assert_eq!(rep.status(), 200);
    assert_eq!(parse_body(&rep)["bad_total"], 1);

    let img = st.handle_request(&Request::get(&format!("/frames/nes/{SHA_A}/title1.png"), "127.0.0.1:8450"));
    assert_eq!(img.status(), 200);
    assert_eq!(img.body_bytes(), TINY_PNG);
}

#[test]
fn verdicts_preserve_custom_ref_accept_stale_bad_and_return_summary() {
    let dir = TempDir::new("vref");
    seed_work(dir.path(), None, None);
    let st = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, false, Overrides::default()).unwrap();

    // Seed verdicts.tsv with a stale bad mark (dropped by recapture) and a custom ref token (`audit-redo @2`).
    std::fs::write(
        dir.path().join("verdicts.tsv"),
        format!(
            "# system\tsha1\tkind\ttake\tverdict\treason\tref\tday\n\
             nes\t{SHA_A}\ttitle\tremoved_take\tbad\tboot\t\t2026-12-20\n\
             nes\t{SHA_A}\tsnap\tplay1\tok\t\taudit-redo @2\t2026-12-20\n"
        ),
    )
    .unwrap();

    let save_v = json!({
        "system": "nes",
        "sha1": SHA_A,
        "title": [{ "take": "title1" }],
        "snap": [{ "take": "play1" }, { "take": "play2" }, { "take": "play3" }, { "take": "play4" }],
        "bad": [{ "kind": "title", "take": "removed_take", "reason": "boot" }]
    });
    let resp = st.handle_request(&Request::post("/api/verdicts", "127.0.0.1:8450", save_v.to_string().into_bytes()));
    assert_eq!(resp.status(), 200, "{}", String::from_utf8_lossy(resp.body_bytes()));
    let body = parse_body(&resp);
    assert_eq!(body["title_picks"], json!(["title1"]));
    assert_eq!(body["play_picks"], json!(["play1", "play2", "play3", "play4"]));
    assert_eq!(body["need_title"], false);
    assert_eq!(body["need_play"], false);
    assert_eq!(body["status"], "finished");
    assert!(body["marks"].as_array().is_some_and(|m| !m.is_empty()));

    let vtxt = std::fs::read_to_string(dir.path().join("verdicts.tsv")).unwrap();
    assert!(vtxt.contains("removed_take\tbad\tboot"), "{vtxt}");
    assert!(vtxt.contains("play1\tbest\t\taudit-redo\t"), "{vtxt}");

    // Saving "none fit" returns empty picks, pending status, and none marks so Done then Back stays consistent.
    let save_none = json!({
        "system": "nes",
        "sha1": SHA_A,
        "title": [],
        "snap": [],
        "none_title": true,
        "none_snap": true
    });
    let resp2 = st.handle_request(&Request::post("/api/verdicts", "127.0.0.1:8450", save_none.to_string().into_bytes()));
    assert_eq!(resp2.status(), 200, "{}", String::from_utf8_lossy(resp2.body_bytes()));
    let body2 = parse_body(&resp2);
    assert_eq!(body2["title_picks"], json!([]));
    assert_eq!(body2["play_picks"], json!([]));
    assert_eq!(body2["status"], "pending");
    let marks2 = body2["marks"].as_array().unwrap();
    assert!(marks2.iter().any(|m| m["kind"] == "title" && m["verdict"] == "none"));
    assert!(marks2.iter().any(|m| m["kind"] == "snap" && m["verdict"] == "none"));
}

#[test]
fn flags_return_updated_status_for_complete_and_reason() {
    let dir = TempDir::new("flags-status");
    seed_work(dir.path(), None, None);

    // Seed a reject-only game (SHA_B): initially `unchecked`, transitions `unchecked <-> blocked` on reason.
    let take_dir_b = dir.path().join("takes/nes").join(&SHA_B[..2]);
    std::fs::create_dir_all(&take_dir_b).unwrap();
    let report_b = json!({
        "ok": true,
        "system": "nes",
        "sha1": SHA_B,
        "name": "Reject Only (USA).nes",
        "av": { "width": 256, "height": 240, "fps": 60 },
        "takes": [],
        "rejects": [{ "kind": "title", "take": "boot1", "frame": 30, "reason": "boot" }]
    });
    std::fs::write(take_dir_b.join(format!("{SHA_B}.json")), report_b.to_string()).unwrap();

    let st = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, false, Overrides::default()).unwrap();

    // Save 1 title + 1 play take marked "Needs play" (`more: true`) on SHA_A -> `pending` until marked complete.
    let save_v = json!({
        "system": "nes",
        "sha1": SHA_A,
        "title": [{ "take": "title1" }],
        "snap": [{ "take": "play1", "more": true }]
    });
    let r_v = st.handle_request(&Request::post("/api/verdicts", "127.0.0.1:8450", save_v.to_string().into_bytes()));
    assert_eq!(r_v.status(), 200);
    assert_eq!(parse_body(&r_v)["status"], "pending");

    let c_on = json!({ "system": "nes", "sha1": SHA_A, "complete": { "enabled": true, "snaps": 1, "why": "single screen" } });
    let r_on = st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", c_on.to_string().into_bytes()));
    assert_eq!(r_on.status(), 200);
    assert_eq!(parse_body(&r_on)["status"], "finished");

    let c_off = json!({ "system": "nes", "sha1": SHA_A, "complete": { "enabled": false } });
    let r_off = st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", c_off.to_string().into_bytes()));
    assert_eq!(r_off.status(), 200);
    assert_eq!(parse_body(&r_off)["status"], "pending");

    let r_set = json!({ "system": "nes", "sha1": SHA_B, "reason": { "code": "broken", "why": "no video" } });
    let resp_set = st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", r_set.to_string().into_bytes()));
    assert_eq!(resp_set.status(), 200);
    assert_eq!(parse_body(&resp_set)["status"], "blocked");

    let r_clr = json!({ "system": "nes", "sha1": SHA_B, "reason": null });
    let resp_clr = st.handle_request(&Request::post("/api/flags", "127.0.0.1:8450", r_clr.to_string().into_bytes()));
    assert_eq!(resp_clr.status(), 200);
    assert_eq!(parse_body(&resp_clr)["status"], "unchecked");
}

#[test]
fn path_traversal_and_no_rom_leak() {
    let dir = TempDir::new("sec");
    let roms = dir.path().join("roms");
    let outside = dir.path().join("outside");
    let frames_out = dir.path().join("frames-out");
    std::fs::create_dir_all(&roms).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.nes"), b"SECRET").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("secret.nes"), roms.join("escape.nes")).unwrap();

    seed_work(dir.path(), Some(&roms), Some(&frames_out));
    let ov = Overrides { roms_dir: Some(roms.clone()), frames_out_dir: Some(frames_out.clone()), ..Overrides::default() };
    let st = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, false, ov).unwrap();

    assert_eq!(st.handle_request(&Request::get("/frames/nes/notasha/title1.png", "127.0.0.1:8450")).status(), 404);
    assert_eq!(st.handle_request(&Request::get(&format!("/frames/nes/{SHA_A}/..%2fsecret.png"), "127.0.0.1:8450")).status(), 404);
    assert_eq!(st.handle_request(&Request::get("/fonts/../Cargo.toml", "127.0.0.1:8450")).status(), 404);

    // Direct escape and symlink escape outside roms_dir must return 403.
    let esc1 = json!({ "path": outside.join("secret.nes").display().to_string() });
    assert_eq!(st.handle_request(&Request::post("/api/jobs/capture", "127.0.0.1:8450", esc1.to_string().into_bytes())).status(), 403);
    #[cfg(unix)]
    {
        let esc2 = json!({ "path": roms.join("escape.nes").display().to_string() });
        assert_eq!(st.handle_request(&Request::post("/api/jobs/capture", "127.0.0.1:8450", esc2.to_string().into_bytes())).status(), 403);
    }

    // Mismatched publish --own output folder refused with 403.
    let bad_pub = json!({ "out": outside.display().to_string() });
    assert_eq!(st.handle_request(&Request::post("/api/publish/own", "127.0.0.1:8450", bad_pub.to_string().into_bytes())).status(), 403);
}

#[test]
fn overview_summary_scan_cost_cores_formulas_publish_diff() {
    let dir = TempDir::new("views");
    let roms = dir.path().join("roms");
    let frames_out = dir.path().join("frames-out");
    std::fs::create_dir_all(&roms).unwrap();
    seed_work(dir.path(), Some(&roms), Some(&frames_out));

    let ov = Overrides { roms_dir: Some(roms), frames_out_dir: Some(frames_out), ..Overrides::default() };
    let st = Studio::new(dir.path().to_path_buf(), vec!["127.0.0.1:8450".into()], true, false, ov).unwrap();

    let cfg = parse_body(&st.handle_request(&Request::get("/api/config", "127.0.0.1:8450")));
    assert_eq!(cfg["config"]["pinned"]["roms_dir"], true);
    assert_eq!(cfg["config"]["pinned"]["cores_dir"], false);

    let ov_json = parse_body(&st.handle_request(&Request::get("/api/overview", "127.0.0.1:8450")));
    assert_eq!(ov_json["totals"]["games"], 1);
    assert_eq!(ov_json["formulas_total"], 1);

    let scan = parse_body(&st.handle_request(&Request::get("/api/scan?system=nes", "127.0.0.1:8450")));
    assert_eq!(scan["total"], 1);
    assert_eq!(scan["rows"][0]["sha1"], SHA_A);

    let cost = parse_body(&st.handle_request(&Request::get("/api/cost", "127.0.0.1:8450")));
    assert_eq!(cost["total_runs"], 1);
    assert_eq!(cost["ok"], 1);

    let cores = parse_body(&st.handle_request(&Request::get("/api/cores", "127.0.0.1:8450")));
    assert!(!cores["cores"].as_array().unwrap().is_empty());

    let formulas = parse_body(&st.handle_request(&Request::get("/api/formulas?system=nes", "127.0.0.1:8450")));
    assert_eq!(formulas["total"], 1);
    let fdet = st.handle_request(&Request::get(&format!("/api/formulas/nes/{SHA_A}"), "127.0.0.1:8450"));
    assert_eq!(fdet.status(), 200);
    assert_eq!(parse_body(&fdet)["sha1"], SHA_A);

    let diff = parse_body(&st.handle_request(&Request::get("/api/publish/diff", "127.0.0.1:8450")));
    assert_eq!(diff["has_not_for_upload"], true);
    assert_eq!(diff["existing_takes"], 1);
    assert_eq!(diff["new_takes"], 7);
    assert_ne!(SHA_A, SHA_B);
}

#[test]
fn job_runner_executes_and_streams_sse() {
    let dir = TempDir::new("sse");
    let roms = dir.path().join("roms");
    std::fs::create_dir_all(&roms).unwrap();
    seed_work(dir.path(), Some(&roms), None);

    // Pick a free loopback port.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap();
    drop(probe);

    let bin = env!("CARGO_BIN_EXE_picture-disc");
    let mut child = Command::new(bin)
        .args(["serve", "--listen", &addr.to_string(), "--work"])
        .arg(dir.path())
        .arg("--roms")
        .arg(&roms)
        // The Hand Play check below needs a server with no cores.
        .env_remove("PICTURE_DISC_CORES")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn picture-disc serve");

    let mut ready = false;
    for _ in 0..40 {
        if let Ok(mut s) = TcpStream::connect(addr) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let req = format!("GET /api/health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(req.as_bytes());
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            if resp.contains("200 OK") {
                ready = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(ready, "serve binary did not become ready");

    // Verify security headers on HTTP responses and raw-socket parser rejects ambiguous headers and %2f traversal.
    let send_raw = |raw: &str| -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    };
    let health = send_raw(&format!("GET /api/health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"));
    assert!(health.contains("X-Frame-Options: DENY"), "{health}");
    assert!(health.contains("Content-Security-Policy:"), "{health}");
    let head_resp = send_raw(&format!("HEAD /api/health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"));
    assert!(head_resp.contains("200 OK"), "{head_resp}");
    assert!(head_resp.ends_with("\r\n\r\n"), "{head_resp}");

    let dup_cl = send_raw(&format!(
        "POST /api/config HTTP/1.1\r\nHost: {addr}\r\nX-Picture-Disc: 1\r\nContent-Length: 2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n{{}}"
    ));
    assert!(dup_cl.starts_with("HTTP/1.1 400"), "{dup_cl}");
    let dup_host = send_raw(&format!("GET /api/health HTTP/1.1\r\nHost: {addr}\r\nHost: {addr}\r\nConnection: close\r\n\r\n"));
    assert!(dup_host.starts_with("HTTP/1.1 400"), "{dup_host}");
    let space_hdr = send_raw(&format!(
        "POST /api/config HTTP/1.1\r\nHost: {addr}\r\nX-Picture-Disc: 1\r\nContent-Length : 2\r\nConnection: close\r\n\r\n{{}}"
    ));
    assert!(space_hdr.starts_with("HTTP/1.1 400"), "{space_hdr}");
    let plus_cl = send_raw(&format!(
        "POST /api/config HTTP/1.1\r\nHost: {addr}\r\nX-Picture-Disc: 1\r\nContent-Length: +2\r\nConnection: close\r\n\r\n{{}}"
    ));
    assert!(plus_cl.starts_with("HTTP/1.1 400"), "{plus_cl}");
    let pct_trav = send_raw(&format!("GET /frames/nes/{SHA_A}/..%2fsecret.png HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"));
    assert!(pct_trav.starts_with("HTTP/1.1 404"), "{pct_trav}");

    // Confirm Hand Play propagates the real `no core` error when cores_dir is empty (before scans overwrite hashes.jsonl).
    let play_payload = format!(r#"{{"system":"nes","sha1":"{SHA_A}"}}"#);
    let play_resp = send_raw(&format!(
        "POST /api/play/start HTTP/1.1\r\nHost: {addr}\r\nX-Picture-Disc: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{play_payload}",
        play_payload.len()
    ));

    // Trigger a real scan job with Connection: close and assert it finishes with state == "done"
    // (verifies PR_SET_PDEATHSIG does not kill jobs when the HTTP connection thread exits).
    let post_resp = send_raw(&format!(
        "POST /api/scan HTTP/1.1\r\nHost: {addr}\r\nX-Picture-Disc: 1\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    ));
    assert!(post_resp.contains("200 OK"), "{post_resp}");
    let mut job_done = false;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(100));
        let jobs_resp = send_raw(&format!("GET /api/jobs HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"));
        if let Some(body) = jobs_resp.split_once("\r\n\r\n").map(|x| x.1) {
            if let Ok(v) = serde_json::from_str::<Value>(body) {
                if v["jobs"].as_array().is_some_and(|a| a.iter().any(|j| j["kind"] == "scan" && j["state"] == "done")) {
                    job_done = true;
                    break;
                }
            }
        }
    }

    // Confirm HEAD /api/events responds immediately with 200 and closes cleanly (does not hang).
    let head_sse = send_raw(&format!("HEAD /api/events HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"));
    assert!(head_sse.starts_with("HTTP/1.1 200 OK"), "{head_sse}");
    assert!(head_sse.contains("Content-Type: text/event-stream"), "{head_sse}");
    assert!(head_sse.ends_with("\r\n\r\n"), "{head_sse}");

    // Confirm /api/events sends SSE framing with initial jobs payload, then verify FIFO order across queued scans.
    let mut sse = TcpStream::connect(addr).unwrap();
    sse.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let sse_req = format!("GET /api/events HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    sse.write_all(sse_req.as_bytes()).unwrap();
    let mut reader = BufReader::new(sse);
    let mut saw_event = false;
    for _ in 0..15 {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        if line.contains("event: jobs") {
            saw_event = true;
            break;
        }
    }
    let fifo_systems = ["gb", "gbc", "nes", "c64", "zx"];
    let mut expected_ids = Vec::new();
    for sys in fifo_systems {
        let payload = format!(r#"{{"system":"{sys}"}}"#);
        let resp = send_raw(&format!(
            "POST /api/scan HTTP/1.1\r\nHost: {addr}\r\nX-Picture-Disc: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ));
        assert!(resp.contains("200 OK"), "{resp}");
        let body = resp.split_once("\r\n\r\n").unwrap().1;
        let v: Value = serde_json::from_str(body).unwrap();
        expected_ids.push(v["id"].as_str().unwrap().to_string());
    }
    let mut started_ids = Vec::new();
    let mut done_ids = std::collections::HashSet::new();
    let mut cur_event = String::new();
    for _ in 0..400 {
        if done_ids.len() == expected_ids.len() {
            break;
        }
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        if let Some(ev) = line.strip_prefix("event: ") {
            cur_event = ev.trim().to_string();
        } else if let Some(data) = line.strip_prefix("data: ") {
            if cur_event == "job_update" {
                if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                    let id = v["id"].as_str().unwrap_or("");
                    if expected_ids.iter().any(|x| x == id) {
                        if v["state"] == "running" && !started_ids.iter().any(|x| x == id) {
                            started_ids.push(id.to_string());
                        }
                        if v["state"] == "done" {
                            done_ids.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    assert!(job_done, "expected scan job to complete with state == done after Connection: close");
    assert!(saw_event, "expected SSE event: jobs frame");
    assert_eq!(done_ids.len(), expected_ids.len(), "expected all 5 FIFO scans to finish");
    assert_eq!(started_ids, expected_ids, "expected scans to start strictly in FIFO order");
    assert!(play_resp.starts_with("HTTP/1.1 500"), "{play_resp}");
    assert!(play_resp.contains("no core"), "expected missing core error in {play_resp}");
}

#[test]
fn all_frontend_js_parses_with_node_check() {
    let ok = Command::new("node").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status();
    if !matches!(ok, Ok(s) if s.success()) {
        eprintln!("skip: node not available");
        return;
    }
    let web_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/serve/web");
    for name in ["app.js", "views_a.js", "views_b.js", "views_c.js"] {
        let p = web_dir.join(name);
        let out = Command::new("node").arg("--check").arg(&p).output().unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn masters_pressing_tags_drive_released_staged_unreleased_and_todo() {
    let dir = TempDir::new("masters-rel");
    let work = dir.path().join("work");
    let roms = dir.path().join("roms");
    let masters = dir.path().join("masters");
    std::fs::create_dir_all(&roms).unwrap();
    std::fs::create_dir_all(masters.join("frames")).unwrap();
    std::fs::create_dir_all(masters.join("adult")).unwrap();
    seed_work(&work, Some(&roms), None);

    let sha_c = "3333333333333333333333333333333333333333"; // finished, staged (not in tag)
    let sha_d = "4444444444444444444444444444444444444444"; // finished, unreleased
    let sha_e = "5555555555555555555555555555555555555555"; // uncaptured (todo)
    let sha_f = "6666666666666666666666666666666666666666"; // finished via adult list, released
    for (sha, name) in [(sha_c, "Staged.nes"), (sha_d, "Unreleased.nes"), (sha_f, "AdultRel.nes")] {
        let td = work.join("takes/nes").join(&sha[..2]);
        std::fs::create_dir_all(&td).unwrap();
        let rep = json!({
            "ok": true, "system": "nes", "sha1": sha, "name": name,
            "takes": [
                { "kind": "title", "take": "t1", "frame": 10, "rank": 1 },
                { "kind": "snap", "take": "p1", "frame": 20, "rank": 1 }
            ],
            "rejects": []
        });
        std::fs::write(td.join(format!("{sha}.json")), rep.to_string()).unwrap();
    }
    // Add SHA_B (captured, finished, released in tag) and uncaptured SHA_E in hashes.jsonl.
    let td_b = work.join("takes/nes").join(&SHA_B[..2]);
    std::fs::create_dir_all(&td_b).unwrap();
    std::fs::write(
        td_b.join(format!("{SHA_B}.json")),
        json!({
            "ok": true, "system": "nes", "sha1": SHA_B, "name": "Released.nes",
            "takes": [
                { "kind": "title", "take": "t1", "frame": 10, "rank": 1 },
                { "kind": "snap", "take": "p1", "frame": 20, "rank": 1 }
            ],
            "rejects": []
        })
        .to_string(),
    )
    .unwrap();
    let extra_hash = json!({
        "path": roms.join("Todo Game (USA).nes").display().to_string(),
        "size": 4, "mtime": 1, "want": "nes", "sha1": sha_e, "system": "nes",
        "headerless": null, "bytes": 4, "error": null, "programs": null, "keyed": 0
    });
    let prev_hashes = std::fs::read_to_string(work.join("hashes.jsonl")).unwrap();
    std::fs::write(work.join("hashes.jsonl"), format!("{prev_hashes}{extra_hash}\n")).unwrap();

    // Mark SHA_B, sha_c, sha_d, sha_f finished (SHA_A stays in_work/unchecked).
    let mut vlines = vec!["# Picture Disc verdicts, format 1: system, sha1, kind, take, verdict, reason, ref, day".to_string()];
    for sha in [SHA_B, sha_c, sha_d, sha_f] {
        vlines.push(format!("nes\t{sha}\ttitle\tt1\tbest\t\t\t2026-12-28"));
        vlines.push(format!("nes\t{sha}\tsnap\tp1\tbest\t\t\t2026-12-28"));
    }
    std::fs::write(work.join("verdicts.tsv"), vlines.join("\n") + "\n").unwrap();

    // Valid fair-use README + initial masters commit tagged pressing/2027-01 with SHA_B (frames) and sha_f (adult).
    std::fs::write(
        masters.join("README.md"),
        "# Masters\n\n## Fair use\nFor criticism, review, news reporting and teaching. No rights claimed. Not for commercial use. Takedown requests honoured.\n",
    )
    .unwrap();
    let hdr = "# Picture Disc index, format 1: system, sha1, list, kind, rank, take, width, height, bytes, frame, recipe, by, day, sha256";
    std::fs::write(
        masters.join("frames/nes.tsv"),
        format!("{hdr}\nnes\t{SHA_B}\tno-intro\ttitle\t1\tt1\t256\t240\t100\t10\tr1\towner\t2026-12-28\tabcd\n"),
    )
    .unwrap();
    std::fs::write(masters.join("adult/nes.tsv"), format!("# Picture Disc adult, format 1: system, sha1, day\nnes\t{sha_f}\t2026-12-28\n"))
        .unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(&masters).args(args).output().unwrap();
        assert!(out.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["add", "."]);
    git(&["commit", "-m", "initial"]);
    git(&["tag", "-a", "pressing/2027-01", "-m", "Pressing 2027-01"]);

    // Stage sha_c in frames/nes.tsv after the pressing tag.
    let old_m = std::fs::read_to_string(masters.join("frames/nes.tsv")).unwrap();
    std::fs::write(
        masters.join("frames/nes.tsv"),
        format!("{old_m}nes\t{sha_c}\tno-intro\ttitle\t1\tt1\t256\t240\t100\t10\tr1\towner\t2026-12-29\tef01\n"),
    )
    .unwrap();

    let ov_cfg = Overrides { roms_dir: Some(roms), masters_dir: Some(masters), ..Overrides::default() };
    let st = Studio::new(work, vec!["127.0.0.1:8450".into()], true, false, ov_cfg).unwrap();

    let ov = parse_body(&st.handle_request(&Request::get("/api/overview", "127.0.0.1:8450")));
    assert_eq!(ov["masters"]["configured"], true);
    assert_eq!(ov["masters"]["latest_pressing"], "2027-01");
    assert_eq!(ov["totals"]["games"], 5);
    assert_eq!(ov["totals"]["todo"], 1);
    assert_eq!(ov["totals"]["in_work"], 1);
    assert_eq!(ov["totals"]["finished"], 4);
    assert_eq!(ov["totals"]["released"], 2);
    assert_eq!(ov["totals"]["staged"], 1);
    assert_eq!(ov["totals"]["unreleased"], 1);

    let rev_rel = parse_body(&st.handle_request(&Request::get("/api/review/nes?list=released", "127.0.0.1:8450")));
    assert_eq!(rev_rel["counts"]["released"], 2);
    assert_eq!(rev_rel["counts"]["staged"], 1);
    assert_eq!(rev_rel["counts"]["unreleased"], 1);
    assert_eq!(rev_rel["games"][0]["release_state"], "released");
    assert_eq!(rev_rel["games"][0]["release_tag"], "2027-01");

    let rev_stg = parse_body(&st.handle_request(&Request::get("/api/review/nes?list=staged", "127.0.0.1:8450")));
    assert_eq!(rev_stg["total"], 1);
    assert_eq!(rev_stg["games"][0]["sha1"], sha_c);

    let rev_unr = parse_body(&st.handle_request(&Request::get("/api/review/nes?list=unreleased", "127.0.0.1:8450")));
    assert_eq!(rev_unr["total"], 1);
    assert_eq!(rev_unr["games"][0]["sha1"], sha_d);

    let diff = parse_body(&st.handle_request(&Request::get("/api/publish/diff", "127.0.0.1:8450")));
    assert_eq!(diff["masters"]["latest_pressing"], "2027-01");
    assert_eq!(diff["masters"]["released_games"], 2);
    assert_eq!(diff["masters"]["staged_games"], 3);
    assert_eq!(diff["masters"]["unreleased_games"], 1);
}
