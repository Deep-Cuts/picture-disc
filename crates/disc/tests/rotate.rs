//! Integration tests for display-rotation flags across contact sheets, the review server, and
//! publishing losslessly rotated PNGs to masters and `--own` folders.

use std::path::PathBuf;

use serde_json::{json, Value};

use disc::review::{Ask, Reply, Site};
use disc::verdicts::{self, Verdict};
use disc::{batch, cores, lists, pixels, publish, rotate, run, sheet, systems};

const DAY: &str = "2026-12-21";
const HOST: &str = "192.168.1.2:8450";
const FAIR_USE: &str = "## Fair use\n\nPictures ship only as fair use, for criticism, review, news reporting or teaching, never for\n\
commercial use. We claim no rights in them. A takedown request is honoured at once.\n";
const WITHDRAWN_HEADER: &str = "# The takedown log: kind, system, key, day, ref, why\n";

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccc";
const Z: &str = "e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1";

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-rotate-it-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ask(site: &Site, method: &str, url: &str, body: &str) -> Reply {
    site.answer(&Ask { method, url, host: HOST, asked: method == "POST", body })
}

fn write_report(work: &std::path::Path, system: &str, sha1: &str, name: &str) {
    let take = "1".repeat(16);
    let r = json!({
        "ok": true,
        "system": system,
        "sha1": sha1,
        "name": name,
        "av": {"width": 224, "height": 144, "fps": 60.0},
        "takes": [{"kind": "title", "frame": 60, "line": "played", "take": take, "rank": 1, "facts": {}}],
        "rejects": [],
    });
    let path = work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, r.to_string()).unwrap();
}

#[test]
fn the_page_embeds_rotate_flags_for_shown_dumps() {
    let work = tmp("sheet");
    write_report(&work, "ws", A, "alpha.ws");
    write_report(&work, "ws", B, "beta.ws");
    write_report(&work, "wsc", C, "gamma.wsc");
    let picked = sheet::reports(&work, Some("ws"));
    let page = || {
        sheet::page_data(&std::fs::read_to_string(sheet::build(&work, Some("ws"), None, None, None, false).unwrap().0).unwrap()).unwrap()
    };
    assert_eq!(page()["rotate"], json!({}));
    assert_eq!(sheet::data(&work, &work.join("sheet-ws.html"), &picked, &[], false)["rotate"], json!({}));

    rotate::set(&work, "ws", B, 90, DAY).unwrap();
    rotate::set(&work, "ws", A, 270, DAY).unwrap();
    rotate::set(&work, "wsc", C, 180, DAY).unwrap();
    let expected = json!({format!("ws:{A}"): 270, format!("ws:{B}"): 90});
    assert_eq!(page()["rotate"], expected);
    assert_eq!(sheet::data(&work, &work.join("sheet-ws.html"), &picked, &[], false)["rotate"], expected);

    std::fs::write(work.join("rotate.tsv"), "bad\tline\n").unwrap();
    assert!(sheet::html(&work, &work.join("sheet-ws.html"), Some("ws"), &picked, false, false, None).is_err());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn the_served_page_sets_and_clears_rotate_flags() {
    let work = tmp("served");
    write_report(&work, "ws", A, "alpha.ws");
    write_report(&work, "wsc", C, "gamma.wsc");
    let site = Site::new(&work, "ws", &[HOST.into()], false);
    let get_rotate = |sys: &str| -> Value {
        let r = ask(&site, "GET", &format!("/{sys}/rotate"), "");
        assert_eq!((r.status, r.what.as_str()), (200, "application/json"));
        serde_json::from_slice(&r.body).unwrap()
    };
    assert_eq!(get_rotate("ws"), json!({}));
    assert_eq!(ask(&site, "GET", "/rotate", "").status, 404);

    let body = json!({"system": "ws", "sha1": A.to_uppercase(), "degrees": 270}).to_string();
    assert_eq!(site.answer(&Ask { method: "POST", url: "/rotate", host: HOST, asked: false, body: &body }).status, 403);
    assert_eq!(site.answer(&Ask { method: "POST", url: "/rotate", host: "elsewhere.example", asked: true, body: &body }).status, 403);
    for bad in [
        "not json".to_string(),
        json!({"system": "ws", "sha1": A}).to_string(),
        json!({"system": "ws", "sha1": A, "degrees": 45}).to_string(),
        json!({"system": "ws", "sha1": A, "degrees": -90}).to_string(),
        json!({"system": "nope", "sha1": A, "degrees": 270}).to_string(),
        json!({"system": "ws", "sha1": "short", "degrees": 270}).to_string(),
        json!({"system": "ws", "sha1": "e".repeat(40), "degrees": 270}).to_string(),
    ] {
        assert_eq!(ask(&site, "POST", "/rotate", &bad).status, 400, "{bad}");
    }
    assert!(!work.join("rotate.tsv").exists());

    let r = ask(&site, "POST", "/rotate", &body);
    assert_eq!((r.status, String::from_utf8(r.body).unwrap().as_str()), (200, "saved\n"));
    assert_eq!(get_rotate("ws"), json!({format!("ws:{A}"): 270}));
    assert_eq!(get_rotate("wsc"), json!({}));
    let page = sheet::page_data(&String::from_utf8(ask(&site, "GET", "/ws", "").body).unwrap()).unwrap();
    assert_eq!(page["rotate"], json!({format!("ws:{A}"): 270}));

    let off = json!({"system": "ws", "sha1": A, "degrees": 0}).to_string();
    assert_eq!(ask(&site, "POST", "/rotate", &off).status, 200);
    assert_eq!(get_rotate("ws"), json!({}));
    assert!(rotate::read(&work.join("rotate.tsv")).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&work);
}

fn setup_dump(work: &std::path::Path, repo: &std::path::Path, system: &str, sha1: &str, lst: &str, size: (u32, u32), px: &[u32]) -> String {
    let (w, h) = size;
    let core = systems::get(system).unwrap().core;
    let pins = cores::pins();
    let mut recipe =
        json!({"runner": run::RUNNER, "core": core, "core_commit": pins[core].commit, "options": {}, "inputs": [], "bios": null});
    let patches: Vec<Value> =
        pins[core].patches.iter().filter(|p| p.changes_frames).map(|p| json!({"name": p.name(), "sha256": p.sha256[..12]})).collect();
    if !patches.is_empty() {
        recipe["core_patches"] = patches.into();
    }
    let take = pixels::take_id(w, h, px);
    let report = json!({
        "ok": true,
        "system": system,
        "sha1": sha1,
        "name": "sample",
        "recipe": recipe,
        "recipe_id": run::recipe_id(&recipe).unwrap(),
        "takes": [{"kind": "title", "frame": 60, "line": "played", "take": take, "rank": 1, "facts": {}}],
        "rejects": [],
    });
    let out = work.join("frames").join(system).join(sha1).join(format!("{take}.png"));
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(out, pixels::png(w, h, px, Some(&pixels::credit(system, sha1))).unwrap()).unwrap();
    batch::save_report(work, &report).unwrap();

    lists::write(
        &lists::kept(work, lst, systems::get(system).unwrap().lists[0]),
        "test",
        &"0".repeat(40),
        &[sha1.to_string()],
        lists::HEADER,
    )
    .unwrap();

    let lid = systems::liner_notes_id(system);
    let path = repo.join("verdicts").join(format!("{lid}.tsv"));
    let old = if path.is_file() { verdicts::read(&path).unwrap() } else { Vec::new() };
    let new = Verdict {
        system: lid.into(),
        sha1: sha1.into(),
        kind: "title".into(),
        take: take.clone(),
        verdict: "ok".into(),
        reason: String::new(),
        r#ref: String::new(),
        day: DAY.into(),
    };
    verdicts::write(&path, &verdicts::merge(&old, &[new], &Default::default())).unwrap();
    take
}

#[test]
fn publish_rotates_pngs_and_writes_rotate_manifests() {
    let root = tmp("publish");
    let (work, repo) = (root.join("work"), root.join("masters"));
    for d in ["data", "frames", "verdicts"] {
        std::fs::create_dir_all(repo.join(d)).unwrap();
    }
    std::fs::write(repo.join("README.md"), format!("# Masters\n\n{FAIR_USE}")).unwrap();
    std::fs::write(repo.join("withdrawn.tsv"), WITHDRAWN_HEADER).unwrap();

    // 4x2 asymmetric test pattern so rotation is unambiguously verified.
    let src_px = vec![
        0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, //
        0xFF00FF, 0x00FFFF, 0x112233, 0x445566,
    ];
    let take_ws = setup_dump(&work, &repo, "ws", A, "no-intro", (4, 2), &src_px);
    let take_wsc = setup_dump(&work, &repo, "wsc", C, "no-intro", (4, 2), &src_px);
    let take_gb = setup_dump(&work, &repo, "gb", Z, "tosec", (4, 2), &src_px);

    rotate::set(&work, "ws", A, 270, DAY).unwrap();
    rotate::set(&work, "wsc", C, 90, DAY).unwrap();
    let pub_ = publish::build(&work, Some(&repo), &[], false, None, DAY).unwrap();

    let ws_png = std::fs::read(repo.join(format!("frames/wonderswan/{A}/{take_ws}.png"))).unwrap();
    let (rw, rh, rpx, rcomment) = pixels::decode_png(&ws_png).unwrap();
    assert_eq!((rw, rh), (2, 4));
    assert_eq!(rpx, pixels::rotate(4, 2, &src_px, 270).unwrap().2);
    assert_eq!(rcomment.as_deref(), Some(pixels::credit("ws", A).as_str()));

    let row_ws = pub_.rows.iter().find(|r| r.system == "wonderswan").unwrap();
    assert_eq!((row_ws.width, row_ws.height, row_ws.bytes), (2, 4, ws_png.len()));
    assert_eq!(row_ws.take, take_ws);
    let manifest = std::fs::read_to_string(repo.join("frames/wonderswan.tsv")).unwrap();
    assert!(manifest.contains(&format!("\t{take_ws}\t2\t4\t{}\t", ws_png.len())));

    // Raw frame in work folder stays untouched at 4x2.
    let raw_png = std::fs::read(work.join(format!("frames/ws/{A}/{take_ws}.png"))).unwrap();
    assert_eq!(pixels::decode_png(&raw_png).unwrap().0, 4);
    assert_eq!(pixels::decode_png(&raw_png).unwrap().1, 2);

    assert_eq!(
        std::fs::read_to_string(repo.join("rotate/wonderswan.tsv")).unwrap(),
        format!("{}\nwonderswan\t{A}\t270\t{DAY}\n", rotate::HEADER)
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("rotate/wonderswancolor.tsv")).unwrap(),
        format!("{}\nwonderswancolor\t{C}\t90\t{DAY}\n", rotate::HEADER)
    );
    assert!(!repo.join("rotate/ws.tsv").exists());
    assert!(!repo.join("rotate/gb.tsv").exists());

    // Clearing rotation removes the masters rotate file and restores unrotated 4x2 PNG.
    rotate::set(&work, "wsc", C, 0, DAY).unwrap();
    publish::build(&work, Some(&repo), &["wsc".to_string()], false, None, DAY).unwrap();
    assert!(!repo.join("rotate/wonderswancolor.tsv").exists());
    let wsc_png = std::fs::read(repo.join(format!("frames/wonderswancolor/{C}/{take_wsc}.png"))).unwrap();
    let (cw, ch, _, _) = pixels::decode_png(&wsc_png).unwrap();
    assert_eq!((cw, ch), (4, 2));

    // --own writes rotate.tsv mapped to Liner Notes ids and rotates exported PNGs.
    let own = root.join("own-rotate");
    publish::build(&work, Some(&repo), &["ws".to_string(), "gb".to_string()], true, Some(&own), DAY).unwrap();
    assert_eq!(std::fs::read_to_string(own.join("rotate.tsv")).unwrap(), format!("{}\nwonderswan\t{A}\t270\t{DAY}\n", rotate::HEADER));
    let own_ws_png = std::fs::read(own.join(format!("wonderswan/{A}/{take_ws}.png"))).unwrap();
    assert_eq!((pixels::decode_png(&own_ws_png).unwrap().0, pixels::decode_png(&own_ws_png).unwrap().1), (2, 4));
    let own_gb_png = std::fs::read(own.join(format!("gb/{Z}/{take_gb}.png"))).unwrap();
    assert_eq!((pixels::decode_png(&own_gb_png).unwrap().0, pixels::decode_png(&own_gb_png).unwrap().1), (4, 2));

    let own_other = root.join("own-rotate-other");
    publish::build(&work, Some(&repo), &["gb".to_string()], true, Some(&own_other), DAY).unwrap();
    assert!(!own_other.join("rotate.tsv").exists());

    let _ = std::fs::remove_dir_all(&root);
}
