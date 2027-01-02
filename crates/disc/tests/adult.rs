//! Integration tests for adult-content flagging across contact sheets, the review server, and
//! publishing to masters and `--own` folders.

use std::path::PathBuf;

use serde_json::{json, Value};

use disc::review::{Ask, Reply, Site};
use disc::verdicts::{self, Verdict};
use disc::{adult, batch, cores, lists, pixels, publish, run, sheet, systems};

const DAY: &str = "2026-12-15";
const HOST: &str = "192.168.1.2:8450";
const FAIR_USE: &str = "## Fair use\n\nPictures ship only as fair use, for criticism, review, news reporting or teaching, never for\n\
commercial use. We claim no rights in them. A takedown request is honoured at once.\n";
const WITHDRAWN_HEADER: &str = "# The takedown log: kind, system, key, day, ref, why\n";

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccc";
const Z: &str = "e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1";

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-adult-it-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ask(site: &Site, method: &str, url: &str) -> Reply {
    site.answer(&Ask { method, url, host: HOST })
}

fn write_report(work: &std::path::Path, system: &str, sha1: &str, name: &str) {
    let take = "1".repeat(16);
    let r = json!({
        "ok": true,
        "system": system,
        "sha1": sha1,
        "name": name,
        "av": {"width": 256, "height": 240, "fps": 60.0},
        "takes": [{"kind": "title", "frame": 60, "line": "played", "take": take, "rank": 1, "facts": {}}],
        "rejects": [],
    });
    let path = work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, r.to_string()).unwrap();
}

#[test]
fn the_page_embeds_adult_flags_for_shown_dumps() {
    let work = tmp("sheet");
    write_report(&work, "nes", A, "alpha.nes");
    write_report(&work, "nes", B, "beta.nes");
    write_report(&work, "gb", C, "gamma.gb");
    let picked = sheet::reports(&work, Some("nes"));
    let page = || {
        sheet::page_data(&std::fs::read_to_string(sheet::build(&work, Some("nes"), None, None, None, false).unwrap().0).unwrap()).unwrap()
    };
    assert_eq!(page()["adult"], json!([]));
    assert_eq!(sheet::data(&work, &work.join("sheet-nes.html"), &picked, &[], false)["adult"], json!([]));

    adult::toggle(&work, "nes", B, true, DAY).unwrap();
    adult::toggle(&work, "nes", A, true, DAY).unwrap();
    adult::toggle(&work, "gb", C, true, DAY).unwrap();
    let expected = json!([format!("nes:{A}"), format!("nes:{B}")]);
    assert_eq!(page()["adult"], expected);
    assert_eq!(sheet::data(&work, &work.join("sheet-nes.html"), &picked, &[], false)["adult"], expected);

    std::fs::write(work.join("adult.tsv"), "bad\tline\n").unwrap();
    assert!(sheet::html(&work, &work.join("sheet-nes.html"), Some("nes"), &picked, false, false, None).is_err());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn the_gallery_lists_adult_games_and_takes_no_tags() {
    let work = tmp("served");
    write_report(&work, "nes", A, "alpha.nes");
    write_report(&work, "nes", B, "beta.nes");
    write_report(&work, "gb", C, "gamma.gb");
    let site = Site::new(&work, "nes", &[HOST.into()], false);
    let page = |url: &str| {
        let r = ask(&site, "GET", url);
        assert_eq!(r.status, 200, "{url}");
        sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap()
    };
    assert_eq!(page("/adult")["games"], json!([]));
    adult::toggle(&work, "nes", B, true, DAY).unwrap();
    adult::toggle(&work, "gb", C, true, DAY).unwrap();
    let tagged = page("/adult");
    let shown: Vec<(&str, &str)> =
        tagged["games"].as_array().unwrap().iter().map(|g| (g["s"].as_str().unwrap(), g["n"].as_str().unwrap())).collect();
    assert_eq!(shown, [("nes", "beta.nes"), ("gb", "gamma.gb")]);
    assert_eq!(tagged["list"], "adult");
    let flags: Vec<bool> = page("/nes")["games"].as_array().unwrap().iter().map(|g| g["a"].as_bool().unwrap()).collect();
    assert_eq!(flags, [false, true]);

    // Nothing on the page tags or untags: any write is refused, and adult.tsv stays as it was.
    let before = std::fs::read(work.join("adult.tsv")).unwrap();
    for url in ["/adult", "/nes/adult", "/marks", "/rotate"] {
        assert_eq!(ask(&site, "POST", url).status, 405, "{url}");
    }
    assert_eq!(ask(&site, "GET", "/nes/adult").status, 404);
    assert_eq!(std::fs::read(work.join("adult.tsv")).unwrap(), before);
    let _ = std::fs::remove_dir_all(&work);
}

fn setup_dump(work: &std::path::Path, repo: &std::path::Path, system: &str, sha1: &str, lst: &str, n: u32) {
    let core = systems::get(system).unwrap().core;
    let pins = cores::pins();
    let mut recipe =
        json!({"runner": run::RUNNER, "core": core, "core_commit": pins[core].commit, "options": {}, "inputs": [], "bios": null});
    let patches: Vec<Value> =
        pins[core].patches.iter().filter(|p| p.changes_frames).map(|p| json!({"name": p.name(), "sha256": p.sha256[..12]})).collect();
    if !patches.is_empty() {
        recipe["core_patches"] = patches.into();
    }
    let (w, h) = if system == "gb" { (160, 144) } else { (256, 240) };
    let px: Vec<u32> = (0..w * h).map(|i| (n.wrapping_mul(0x10101) + (i % 7) * 0x20) & 0xFFFFFF).collect();
    let take = pixels::take_id(w, h, &px);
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
    std::fs::write(out, pixels::png(w, h, &px, Some(&pixels::credit(system, sha1))).unwrap()).unwrap();
    batch::save_report(work, &report).unwrap();

    lists::write(
        &lists::kept(work, lst, systems::get(system).unwrap().lists[0]),
        "test",
        &"0".repeat(40),
        &[sha1.to_string()],
        lists::HEADER,
    )
    .unwrap();

    let lid = systems::masters_id(system);
    let path = repo.join("verdicts").join(format!("{lid}.tsv"));
    let old = if path.is_file() { verdicts::read(&path).unwrap() } else { Vec::new() };
    let new = Verdict {
        system: lid.into(),
        sha1: sha1.into(),
        kind: "title".into(),
        take,
        verdict: "ok".into(),
        reason: String::new(),
        r#ref: String::new(),
        day: DAY.into(),
    };
    verdicts::write(&path, &verdicts::merge(&old, &[new], &Default::default())).unwrap();
}

#[test]
fn publish_writes_and_removes_masters_adult_and_own_adult() {
    let root = tmp("publish");
    let (work, repo) = (root.join("work"), root.join("masters"));
    for d in ["data", "frames", "verdicts"] {
        std::fs::create_dir_all(repo.join(d)).unwrap();
    }
    std::fs::write(repo.join("README.md"), format!("# Masters\n\n{FAIR_USE}")).unwrap();
    std::fs::write(repo.join("withdrawn.tsv"), WITHDRAWN_HEADER).unwrap();

    setup_dump(&work, &repo, "nes", A, "no-intro", 1);
    setup_dump(&work, &repo, "gb", C, "tosec", 2);
    setup_dump(&work, &repo, "zx", Z, "tosec", 3);

    adult::toggle(&work, "nes", A, true, DAY).unwrap();
    adult::toggle(&work, "zx", Z, true, DAY).unwrap();
    adult::toggle(&work, "gb", C, true, DAY).unwrap();
    let pub_ = publish::build(&work, Some(&repo), &[], false, None, DAY).unwrap();

    assert_eq!(std::fs::read_to_string(repo.join("adult/nes.tsv")).unwrap(), format!("{}\nnes\t{A}\t{DAY}\n", adult::HEADER));
    assert_eq!(std::fs::read_to_string(repo.join("adult/zxspectrum.tsv")).unwrap(), format!("{}\nzxspectrum\t{Z}\t{DAY}\n", adult::HEADER));
    assert_eq!(std::fs::read_to_string(repo.join("adult/gb.tsv")).unwrap(), format!("{}\ngb\t{C}\t{DAY}\n", adult::HEADER));
    assert!(!repo.join("adult/zx.tsv").exists());

    // Adult PNGs are withheld from masters while formulas and local PNGs remain.
    for (sys, lid, sha) in [("nes", "nes", A), ("gb", "gb", C), ("zx", "zxspectrum", Z)] {
        assert!(!repo.join("frames").join(format!("{lid}.tsv")).exists());
        assert!(!repo.join("frames").join(lid).exists());
        assert!(repo.join("formulas").join(lid).join(format!("{sha}.json")).is_file());
        assert!(pub_.refused.iter().any(|r| r[0] == sys && r[1] == sha && r[4] == "adult"));
        assert!(std::fs::read_dir(work.join("frames").join(sys).join(sha)).unwrap().next().is_some());
    }

    // Untagging allows PNGs to publish into masters.
    adult::toggle(&work, "gb", C, false, DAY).unwrap();
    publish::build(&work, Some(&repo), &["gb".to_string()], false, None, DAY).unwrap();
    assert!(!repo.join("adult/gb.tsv").exists());
    assert!(repo.join("adult/nes.tsv").is_file());
    assert!(repo.join("adult/zxspectrum.tsv").is_file());
    assert!(repo.join("frames/gb.tsv").is_file());
    assert!(repo.join("frames/gb").join(C).is_dir());

    // Re-tagging removes previously published PNGs from masters while keeping the formula and local PNGs.
    adult::toggle(&work, "gb", C, true, DAY).unwrap();
    let retagged = publish::build(&work, Some(&repo), &["gb".to_string()], false, None, DAY).unwrap();
    assert!(retagged.removed.iter().any(|p| p.starts_with(&format!("frames/gb/{C}/"))));
    assert!(!repo.join("frames/gb.tsv").exists());
    assert!(!repo.join("frames/gb").join(C).exists());
    assert!(repo.join("formulas/gb").join(format!("{C}.json")).is_file());
    assert!(std::fs::read_dir(work.join("frames/gb").join(C)).unwrap().next().is_some());

    // Untag gb again so subsequent --own assertions match the original state.
    adult::toggle(&work, "gb", C, false, DAY).unwrap();

    let own = root.join("own-adult");
    publish::build(&work, Some(&repo), &["zx".to_string(), "nes".to_string()], true, Some(&own), DAY).unwrap();
    assert_eq!(
        std::fs::read_to_string(own.join("adult.tsv")).unwrap(),
        format!("{}\nnes\t{A}\t{DAY}\nzxspectrum\t{Z}\t{DAY}\n", adult::HEADER)
    );
    assert!(own.join("index.tsv").is_file());
    assert!(std::fs::read_dir(own.join("nes").join(A)).unwrap().next().is_some());
    assert!(std::fs::read_dir(own.join("zxspectrum").join(Z)).unwrap().next().is_some());

    adult::toggle(&work, "nes", A, false, DAY).unwrap();
    adult::toggle(&work, "zx", Z, false, DAY).unwrap();
    adult::toggle(&work, "gb", C, true, DAY).unwrap();
    let own_other = root.join("own-adult-other");
    publish::build(&work, Some(&repo), &["nes".to_string()], true, Some(&own_other), DAY).unwrap();
    assert!(!own_other.join("adult.tsv").exists());

    std::fs::remove_file(work.join("adult.tsv")).unwrap();
    let own_none = root.join("own-adult-none");
    publish::build(&work, Some(&repo), &[], true, Some(&own_none), DAY).unwrap();
    assert!(!own_none.join("adult.tsv").exists());

    let _ = std::fs::remove_dir_all(&root);
}

// Masters writes each system's files whole, and several machines share one: publishing one of
// them must not drop the others' pictures.
#[test]
fn publish_of_a_folded_machine_keeps_the_system_it_joins() {
    let root = tmp("folded");
    let (work, repo) = (root.join("work"), root.join("masters"));
    for d in ["data", "frames", "verdicts"] {
        std::fs::create_dir_all(repo.join(d)).unwrap();
    }
    std::fs::write(repo.join("README.md"), format!("# Masters\n\n{FAIR_USE}")).unwrap();
    std::fs::write(repo.join("withdrawn.tsv"), WITHDRAWN_HEADER).unwrap();
    setup_dump(&work, &repo, "msx", A, "tosec", 1);
    setup_dump(&work, &repo, "msx2", C, "tosec", 2);
    for only in ["msx2", "msx", "msx2"] {
        publish::build(&work, Some(&repo), &[only.to_string()], false, None, DAY).unwrap();
        let manifest = std::fs::read_to_string(repo.join("frames/msx.tsv")).unwrap();
        assert!(manifest.contains(A) && manifest.contains(C), "{only}: {manifest}");
        assert_eq!(verdicts::read(&repo.join("verdicts/msx.tsv")).unwrap().len(), 2, "{only}");
        assert!(!repo.join("frames/msx2.tsv").exists());
    }
    for (ours, theirs) in [("naomi", "arcade"), ("pcecd", "pcengine"), ("bsx", "snes"), ("n64dd", "n64"), ("cdtv", "amiga")] {
        assert_eq!(systems::masters_id(ours), theirs, "{ours}");
    }
    write_report(&work, "scummvm", Z, "sample");
    let sv = Verdict {
        system: "scummvm".into(),
        sha1: Z.into(),
        kind: "title".into(),
        take: "1".repeat(16),
        verdict: "ok".into(),
        reason: String::new(),
        r#ref: String::new(),
        day: DAY.into(),
    };
    verdicts::write(&work.join("verdicts.tsv"), &[sv]).unwrap();
    publish::build(&work, Some(&repo), &["scummvm".to_string()], false, None, DAY).unwrap();
    assert!(!repo.join("frames/scummvm.tsv").exists());
    assert!(!repo.join("verdicts/scummvm.tsv").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn publish_expands_arcade_adult_with_mame_machine_sha() {
    use sha1::{Digest, Sha1};

    let root = tmp("arcade-adult");
    let (work, repo) = (root.join("work"), root.join("masters"));
    for d in ["data", "frames", "verdicts", "games"] {
        std::fs::create_dir_all(repo.join(d)).unwrap();
    }
    std::fs::create_dir_all(work.join("games")).unwrap();
    std::fs::write(repo.join("README.md"), format!("# Masters\n\n{FAIR_USE}")).unwrap();
    std::fs::write(repo.join("withdrawn.tsv"), WITHDRAWN_HEADER).unwrap();

    let zip_sha = "d".repeat(40);
    let mame_sha = pixels::hex(&Sha1::digest(b"mame/galpanic"));
    std::fs::write(work.join("games/arcade.tsv"), format!("game\tgalpanic\t{zip_sha}\tGals Panic\n")).unwrap();

    let core = systems::get("arcade").unwrap().core;
    let pins = cores::pins();
    let mut recipe =
        json!({"runner": run::RUNNER, "core": core, "core_commit": pins[core].commit, "options": {}, "inputs": [], "bios": null});
    let patches: Vec<Value> =
        pins[core].patches.iter().filter(|p| p.changes_frames).map(|p| json!({"name": p.name(), "sha256": p.sha256[..12]})).collect();
    if !patches.is_empty() {
        recipe["core_patches"] = patches.into();
    }
    let (w, h) = (256u32, 240u32);
    let px: Vec<u32> = (0..w * h).map(|i| ((i % 13) * 0x111111) & 0xFFFFFF).collect();
    let take = pixels::take_id(w, h, &px);
    let report = json!({
        "ok": true,
        "system": "arcade",
        "sha1": zip_sha,
        "name": "galpanic.zip",
        "recipe": recipe,
        "recipe_id": run::recipe_id(&recipe).unwrap(),
        "takes": [{"kind": "title", "frame": 60, "line": "played", "take": take, "rank": 1, "facts": {}}],
        "rejects": [],
    });
    let out = work.join("frames/arcade").join(&zip_sha).join(format!("{take}.png"));
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(out, pixels::png(w, h, &px, Some(&pixels::credit("arcade", &zip_sha))).unwrap()).unwrap();
    batch::save_report(&work, &report).unwrap();

    let vpath = repo.join("verdicts/arcade.tsv");
    let v = Verdict {
        system: "arcade".into(),
        sha1: zip_sha.clone(),
        kind: "title".into(),
        take,
        verdict: "ok".into(),
        reason: String::new(),
        r#ref: String::new(),
        day: DAY.into(),
    };
    verdicts::write(&vpath, &[v]).unwrap();
    adult::toggle(&work, "arcade", &zip_sha, true, DAY).unwrap();

    publish::build(&work, Some(&repo), &["arcade".to_string()], false, None, DAY).unwrap();
    let mut expected = [zip_sha.clone(), mame_sha.clone()];
    expected.sort();
    assert_eq!(
        std::fs::read_to_string(repo.join("adult/arcade.tsv")).unwrap(),
        format!("{}\narcade\t{}\t{DAY}\narcade\t{}\t{DAY}\n", adult::HEADER, expected[0], expected[1])
    );
    assert!(!repo.join("frames/arcade.tsv").exists());
    assert!(repo.join("formulas/arcade").join(format!("{zip_sha}.json")).is_file());

    let own = root.join("own-arcade");
    publish::build(&work, Some(&repo), &["arcade".to_string()], true, Some(&own), DAY).unwrap();
    assert_eq!(
        std::fs::read_to_string(own.join("adult.tsv")).unwrap(),
        format!("{}\narcade\t{}\t{DAY}\narcade\t{}\t{DAY}\n", adult::HEADER, expected[0], expected[1])
    );

    let _ = std::fs::remove_dir_all(&root);
}
