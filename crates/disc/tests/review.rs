//! The contact sheet's data, verdict
//! import and the list's check, re-ranking, publishing into a scratch masters from a
//! made-up work folder, and the takedown log. Nothing runs a core or reaches GitHub.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use disc::publish::{self, Error, Published};
use disc::review::{Ask, Reply, Site};
use disc::takedowns::{self, Gone};
use disc::verdicts::{self, Verdict};
use disc::{batch, cores, lists, pixels, run, sheet, systems, takes};

const DAY: &str = "2026-12-15";
const FAIR_USE: &str = "## Fair use\n\nPictures ship only as fair use, for criticism, review, news reporting or teaching, never for\n\
commercial use. We claim no rights in them. A takedown request is honoured at once.\n";
const WITHDRAWN_HEADER: &str = "# The takedown log: kind, system, key, day, ref, why\n";

fn rep(c: &str, n: usize) -> String {
    c.repeat(n)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-review-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn bin(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_picture-disc")).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into())
}

fn v(system: &str, sha1: &str, kind: &str, take: &str, verdict: &str, reason: &str, r: &str) -> Verdict {
    Verdict {
        system: system.into(),
        sha1: sha1.into(),
        kind: kind.into(),
        take: take.into(),
        verdict: verdict.into(),
        reason: reason.into(),
        r#ref: r.into(),
        day: DAY.into(),
    }
}

// -- the contact sheet ------------------------------------------------------------------------

fn snap() -> Value {
    json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": false, "moves": 0.8,
           "steady": false, "fallback": false, "apart": 0.6, "logo": 0.1})
}

fn screen() -> String {
    rep("1", 3 * 16 * 12)
}

/// test_sheet.take: a kept take (with a rank) or a turned-down one (with reasons).
fn take(kind: &str, n: u32, rank: Option<u32>, reasons: &[&str], facts: Value) -> Value {
    let mut f = snap();
    for (k, x) in facts.as_object().unwrap() {
        f[k] = x.clone();
    }
    let mut t = json!({"kind": kind, "frame": 60 * n, "line": "played", "take": rep(&n.to_string(), 16), "facts": f});
    match rank {
        None => {
            t["reason"] = reasons[0].into();
            t["reasons"] = json!(reasons);
            t["score"] = json!(f64::from(n) / 10.0);
        }
        Some(r) => {
            t["rank"] = r.into();
            t["score"] = json!(1.0 - f64::from(r) / 10.0);
        }
    }
    t
}

fn kept(kind: &str, n: u32, rank: u32) -> Value {
    take(kind, n, Some(rank), &[], json!({}))
}

fn turned(kind: &str, n: u32, reasons: &[&str], facts: Value) -> Value {
    take(kind, n, None, reasons, facts)
}

struct Sheet {
    work: PathBuf,
    a: String,
    b: String,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

impl Sheet {
    fn new(name: &str) -> Sheet {
        let s = Sheet { work: tmp(&format!("sheet-{name}")), a: rep("ab", 20), b: rep("cd", 20) };
        s.report(
            &s.a,
            "zeta.nes",
            vec![kept("title", 1, 1), kept("snap", 2, 1), kept("snap", 3, 2)],
            vec![
                turned("snap", 4, &["fade", "still"], json!({"fade": true})),
                turned("title", 5, &["text"], json!({"screen": screen()})),
                turned("snap", 6, &["blank"], json!({})),
            ],
            "nes",
        );
        s.report(&s.b, "alpha.nes", vec![kept("title", 7, 1)], vec![], "nes");
        s.report(&rep("ef", 20), "beta.gb", vec![kept("title", 8, 1)], vec![], "gb");
        s
    }

    fn report(&self, sha1: &str, name: &str, kept: Vec<Value>, rejects: Vec<Value>, system: &str) {
        let r = json!({"ok": true, "system": system, "sha1": sha1, "name": name,
                       "av": {"width": 256, "height": 240, "fps": 60.0}, "takes": kept, "rejects": rejects});
        let path = self.work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, r.to_string()).unwrap();
    }

    fn page(&self, path: &Path) -> Value {
        sheet::page_data(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn w(&self) -> &str {
        self.work.to_str().unwrap()
    }
}

#[test]
fn test_the_page_holds_each_dump_kept_first_then_its_rejects_best_first() {
    let s = Sheet::new("order");
    let (path, n) = sheet::build(&s.work, Some("nes"), None, None, None, false).unwrap();
    assert_eq!((path.clone(), n), (s.work.join("sheet-nes.html"), 2));
    let page = s.page(&path);
    let names: Vec<&str> = page["dumps"].as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["alpha.nes", "zeta.nes"]);
    let zeta = &page["dumps"][1];
    let got: Vec<(char, Value, Value)> = zeta["takes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["take"].as_str().unwrap().chars().next().unwrap(),
                t.get("rank").cloned().unwrap_or(Value::Null),
                t.get("reasons").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ('1', json!(1), Value::Null),
            ('2', json!(1), Value::Null),
            ('3', json!(2), Value::Null),
            ('5', Value::Null, json!(["text"])),
            ('6', Value::Null, json!(["blank"])),
            ('4', Value::Null, json!(["fade", "still"])),
        ]
    );
    assert_eq!(zeta["takes"][0]["src"], format!("frames/nes/{}/{}.png", s.a, rep("1", 16)));
    assert_eq!(
        (&zeta["w"], &zeta["h"], &page["systems"], &page["header"]),
        (&json!(256), &json!(240), &json!(["nes"]), &json!(verdicts::HEADER))
    );
    assert!(!std::fs::read_to_string(&path).unwrap().contains("__DATA__"));
}

#[test]
fn test_the_page_sizes_mixed_aspect_takes_from_frames() {
    let s = Sheet::new("aspect");
    let sha = rep("12", 20);
    let r = json!({
        "ok": true,
        "system": "dos",
        "sha1": sha,
        "name": "Mixed",
        "av": {"width": 640, "height": 400, "fps": 70.0},
        "takes": [kept("title", 1, 1), kept("snap", 2, 1)],
        "rejects": [],
        "frames": [
            {"take": rep("1", 16), "width": 640, "height": 480},
            {"take": rep("2", 16), "width": 256, "height": 224},
        ],
    });
    let rp = s.work.join("takes/dos").join(&sha[..2]).join(format!("{sha}.json"));
    std::fs::create_dir_all(rp.parent().unwrap()).unwrap();
    std::fs::write(rp, r.to_string()).unwrap();
    let (path, n) = sheet::build(&s.work, Some("dos"), None, None, None, false).unwrap();
    assert_eq!(n, 1);
    let d = &s.page(&path)["dumps"][0];
    assert_eq!((&d["w"], &d["h"]), (&json!(640), &json!(480)));
    assert!(d["takes"][0].get("w").is_none() && d["takes"][0].get("h").is_none());
    assert_eq!((&d["takes"][1]["w"], &d["takes"][1]["h"]), (&json!(256), &json!(224)));
}

#[test]
fn test_frames_are_named_from_where_the_page_is() {
    let s = Sheet::new("rel");
    let out = s.work.join("elsewhere").join("s.html");
    sheet::build(&s.work, Some("gb"), None, Some(&out), None, false).unwrap();
    assert_eq!(s.page(&out)["dumps"][0]["takes"][0]["src"], format!("../frames/gb/{}/{}.png", rep("ef", 20), rep("8", 16)));
}

#[test]
fn test_the_page_script_parses() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: needs node");
        return;
    }
    let s = Sheet::new("node");
    let page = std::fs::read_to_string(sheet::build(&s.work, Some("nes"), None, None, None, false).unwrap().0).unwrap();
    let start = page.find("<script>\n").unwrap() + "<script>\n".len();
    let script = &page[start..start + page[start..].find("</script>").unwrap()];
    let file = s.work.join("page.js");
    std::fs::write(&file, script).unwrap();
    let run = Command::new("node").arg("--check").arg(&file).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(script.contains("function show(")); // the quick view
}

#[test]
fn test_a_sample_is_that_many_dumps_and_the_same_for_a_seed() {
    let s = Sheet::new("sample");
    let (_, n) = sheet::build(&s.work, None, Some(2), None, Some(3), false).unwrap();
    let shas = |p: &Value| p["dumps"].as_array().unwrap().iter().map(|d| d["sha1"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let first = shas(&s.page(&s.work.join("sheet-all-sample.html")));
    sheet::build(&s.work, None, Some(2), None, Some(3), false).unwrap();
    assert_eq!((n, first.len()), (2, 2));
    assert_eq!(shas(&s.page(&s.work.join("sheet-all-sample.html"))), first);
}

#[test]
fn test_the_page_opens_with_the_marks_so_far() {
    let s = Sheet::new("marks");
    verdicts::write(
        &s.work.join("verdicts.tsv"),
        &[v("nes", &s.a, "snap", &rep("2", 16), "best", "", "#4"), v("gb", &rep("ef", 20), "title", &rep("8", 16), "ok", "", "")],
    )
    .unwrap();
    let marks = &s.page(&sheet::build(&s.work, Some("nes"), None, None, None, false).unwrap().0)["marks"];
    assert_eq!(marks, &json!({format!("nes:{}:snap:{}", s.a, rep("2", 16)): {"verdict": "best", "reason": "", "ref": "#4", "day": DAY}}));
}

/// An agent's picks go into the page apart from the marks.
#[test]
fn the_page_holds_suggestions_apart_from_marks() {
    let s = Sheet::new("suggest");
    let page = || s.page(&sheet::build(&s.work, Some("nes"), None, None, None, false).unwrap().0);
    assert_eq!(page()["suggest"], json!({}));
    verdicts::write(&s.work.join("suggestions.tsv"), &[v("nes", &s.a, "title", "*", "none", "", "")]).unwrap();
    let page = page();
    assert_eq!(page["marks"], json!({}));
    assert_eq!(page["suggest"][format!("nes:{}:title:*", s.a)]["verdict"], "none");
}

// -- the page served (picture-disc review) -------------------------------------------------------

const HOST: &str = "192.168.1.2:8450";

fn ask(site: &Site, method: &str, url: &str, body: &str) -> Reply {
    site.answer(&Ask { method, url, host: HOST, asked: method == "POST", body })
}

#[test]
fn the_served_page_takes_a_games_marks_as_they_are_made() {
    let s = Sheet::new("served");
    let site = Site::new(&s.work, "nes", &[HOST.into(), "audit.example".into()], false);
    assert_eq!((ask(&site, "GET", "/", "").status, ask(&site, "GET", "/", "").what.as_str()), (302, "/nes"));
    let page = || sheet::page_data(&String::from_utf8(ask(&site, "GET", "/nes", "").body).unwrap()).unwrap();
    assert_eq!((page()["live"].clone(), page()["id"].clone(), page()["marks"].clone()), (json!(true), json!("live-nes"), json!({})));
    let other = v("gb", &rep("d", 40), "title", "*", "none", "", "");
    let was = v("nes", &s.a, "snap", &rep("2", 16), "bad", "", "");
    verdicts::write(&s.work.join("verdicts.tsv"), &[other.clone(), was]).unwrap();
    let new = v("nes", &s.a, "title", "*", "none", "", "");
    let sent = format!("{}\n# sheet: nes:{}\n{}\n", verdicts::HEADER, s.a, new.line());
    assert_eq!(ask(&site, "POST", "/marks", &sent).status, 200);
    assert_eq!(verdicts::read(&s.work.join("verdicts.tsv")).unwrap(), [other.clone(), new]); // the game's old mark went, the other game's stayed
    assert_eq!(page()["marks"][format!("nes:{}:title:*", s.a)]["verdict"], "none");
    let marks: Value = serde_json::from_slice(&ask(&site, "GET", "/nes/marks", "").body).unwrap();
    assert_eq!(marks, page()["marks"]);
    assert_eq!(ask(&site, "POST", "/marks", &format!("# sheet: nes:{}\n", s.a)).status, 200); // and undone
    assert_eq!(verdicts::read(&s.work.join("verdicts.tsv")).unwrap(), [other]);
}

#[test]
fn the_front_page_says_what_is_ready() {
    let s = Sheet::new("front");
    let file = s.work.join("board.toml");
    let site = Site::new(&s.work, "nes", &[HOST.into()], false).with_board(Some(file.clone()));
    assert_eq!(ask(&site, "GET", "/", "").status, 500); // no file yet, and it says so
    std::fs::write(
        &file,
        "[[system]]\nname = \"NES\"\nid = \"nes\"\nstage = \"ready\"\n\n[[system]]\nname = \"Amiga\"\nstage = \"later\"\nfiles = 2600\n",
    )
    .unwrap();
    let front = || {
        let r = ask(&site, "GET", "/", "");
        assert_eq!(r.status, 200);
        sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap()["systems"].clone()
    };
    let now = front();
    assert_eq!((&now[0]["count"]["games"], &now[0]["count"]["left"], &now[0]["count"]["reviewed"]), (&json!(2), &json!(2), &json!(0)));
    assert_eq!((&now[1]["name"], &now[1]["files"], &now[1]["count"]), (&json!("Amiga"), &json!(2600), &Value::Null));
    let none = |kind| v("nes", &s.b, kind, "*", "none", "", "").line();
    let sent = format!("{}\n# sheet: nes:{}\n{}\n{}\n", verdicts::HEADER, s.b, none("title"), none("snap"));
    assert_eq!(ask(&site, "POST", "/marks", &sent).status, 200);
    let now = front();
    assert_eq!((&now[0]["count"]["left"], &now[0]["count"]["reviewed"], &now[0]["count"]["unfinished"]), (&json!(1), &json!(1), &json!(1)));
    // Counts are kept between loads, but a game captured since counts at once.
    s.report(&rep("12", 20), "gamma.nes", vec![kept("title", 9, 1)], vec![], "nes");
    assert_eq!((&front()[0]["count"]["games"], &front()[0]["count"]["left"]), (&json!(3), &json!(2)));
}

#[test]
fn the_served_page_filters_by_only_and_set_and_board_counts_sets() {
    let s = Sheet::new("subset");
    let file = s.work.join("board.toml");
    std::fs::write(
        &file,
        "[[system]]\nname = \"NES sample\"\nid = \"nes\"\nset = \"sample1\"\nstage = \"ready\"\n\n[[system]]\nname = \"NES\"\nid = \"nes\"\nstage = \"ready\"\n",
    )
    .unwrap();
    let review_dir = s.work.join("review");
    std::fs::create_dir_all(&review_dir).unwrap();
    std::fs::write(review_dir.join("sample1.txt"), format!("# sample comment\ngb\t{}\nnes\t{}\n{}\n", rep("f", 40), s.b, s.b)).unwrap();
    let site = Site::new(&s.work, "nes", &[HOST.into()], false).with_board(Some(file));

    let r_only = ask(&site, "GET", &format!("/nes?only={}", s.a), "");
    assert_eq!(r_only.status, 200);
    let d_only = sheet::page_data(&String::from_utf8(r_only.body).unwrap()).unwrap();
    assert_eq!(d_only["sample"], json!(true));
    assert!(d_only["id"].as_str().unwrap().starts_with("live-nes-only-"));
    assert_eq!(d_only["dumps"].as_array().unwrap().len(), 1);
    assert_eq!(d_only["dumps"][0]["sha1"], json!(s.a));

    let r_set = ask(&site, "GET", "/nes?set=sample1", "");
    assert_eq!(r_set.status, 200);
    let d_set = sheet::page_data(&String::from_utf8(r_set.body).unwrap()).unwrap();
    assert_eq!(d_set["sample"], json!(true));
    assert_eq!(d_set["id"], json!("live-nes-set-sample1"));
    assert_eq!(d_set["dumps"].as_array().unwrap().len(), 1);
    assert_eq!(d_set["dumps"][0]["sha1"], json!(s.b));

    assert_eq!(ask(&site, "GET", "/nes?set=missing", "").status, 404);
    assert_eq!(ask(&site, "GET", "/nes?set=../foo", "").status, 404);
    assert_eq!(ask(&site, "GET", "/nes?only=notasha", "").status, 400);

    let r_front = ask(&site, "GET", "/", "");
    assert_eq!(r_front.status, 200);
    let systems = sheet::page_data(&String::from_utf8(r_front.body).unwrap()).unwrap()["systems"].clone();
    assert_eq!((&systems[0]["set"], &systems[0]["count"]["games"]), (&json!("sample1"), &json!(1)));
    assert_eq!(&systems[1]["count"]["games"], &json!(2));
    std::fs::write(review_dir.join("sample1.txt"), format!("{}\n{}\n", s.a, s.b)).unwrap(); // the set grew
    let systems = sheet::page_data(&String::from_utf8(ask(&site, "GET", "/", "").body).unwrap()).unwrap()["systems"].clone();
    assert_eq!(&systems[0]["count"]["games"], &json!(2));
}

#[test]
fn the_server_gives_out_frames_and_nothing_else() {
    let s = Sheet::new("served-only");
    let site = Site::new(&s.work, "nes", &[HOST.into(), "audit.example".into()], false);
    let folder = s.work.join("frames/nes").join(&s.a);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("abc1.png"), b"png").unwrap();
    std::fs::write(folder.join("notes.txt"), b"no").unwrap();
    let frame = format!("/frames/nes/{}/abc1.png", s.a);
    assert_eq!(ask(&site, "GET", &frame, ""), Reply { status: 200, what: "image/png".into(), body: b"png".to_vec() });
    let (text, up) = (format!("/frames/nes/{}/notes.txt", s.a), format!("/frames/nes/{}/../../x.png", s.a));
    for url in [text.as_str(), up.as_str(), "/verdicts.tsv", "/frames/nes/../abc1.png", "/frames/../x/abc1.png", "/nosuch", "/marks"] {
        assert_eq!(ask(&site, "GET", url, "").status, 404, "{url}");
    }
    let sent = format!("# sheet: nes:{}\n", s.a);
    let from = |host, asked, body| site.answer(&Ask { method: "POST", url: "/marks", host, asked, body }).status;
    assert_eq!(from("elsewhere.example", true, sent.as_str()), 403);
    assert_eq!(from("audit.example", true, ""), 400); // its other name
    assert_eq!(from(HOST, false, sent.as_str()), 403);
    let unnamed = v("nes", &s.a, "title", "*", "none", "", "").line();
    let missing = format!("# sheet: nes:{}\n", rep("e", 40));
    for bad in ["", "nonsense", unnamed.as_str(), missing.as_str(), "# sheet: ../x:0000000000000000000000000000000000000000\n"] {
        assert_eq!(from(HOST, true, bad), 400, "{bad}");
    }
    assert!(!s.work.join("verdicts.tsv").exists());
}

#[test]
fn the_server_answers_over_a_connection_kept_open() {
    use std::io::{BufRead, BufReader, Read, Write};
    let s = Sheet::new("served-tcp");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let site = Site::new(&s.work, "nes", &[at.to_string()], false);
    std::thread::spawn(move || disc::review::serve(site, &listener));
    let idle: Vec<_> = (0..12).map(|_| std::net::TcpStream::connect(at).unwrap()).collect(); // as a browser opens ahead
    let mut to = std::net::TcpStream::connect(at).unwrap();
    to.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
    let mut from = BufReader::new(to.try_clone().unwrap());
    let body = format!("# sheet: nes:{}\n{}\n", s.a, v("nes", &s.a, "title", "*", "none", "", "").line());
    let post = format!("POST /marks HTTP/1.1\r\nhost: {at}\r\nx-picture-disc: 1\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    for (request, want) in [
        (post, "200"),
        (format!("GET /nes HTTP/1.1\r\nHost: {at}\r\nAccept-Encoding: gzip\r\n\r\n"), "200"),
        ("GET / HTTP/1.1\r\n\r\n".into(), "403"),
    ] {
        to.write_all(request.as_bytes()).unwrap();
        let (mut first, mut length) = (String::new(), 0);
        from.read_line(&mut first).unwrap();
        assert_eq!(first.split(' ').nth(1).unwrap().trim(), want);
        loop {
            let mut l = String::new();
            from.read_line(&mut l).unwrap();
            if l == "\r\n" {
                break;
            }
            if let Some(n) = l.strip_prefix("Content-Length: ") {
                length = n.trim().parse().unwrap();
            }
        }
        from.read_exact(&mut vec![0; length]).unwrap();
    }
    assert_eq!(verdicts::read(&s.work.join("verdicts.tsv")).unwrap().len(), 1);
    to.write_all(format!("GET /nes/marks HTTP/1.0\r\nHost: {at}\r\nConnection: close\r\n\r\n").as_bytes()).unwrap(); // as a proxy asks
    let mut rest = String::new();
    from.read_to_string(&mut rest).unwrap(); // ends, so it closed
    assert!(rest.starts_with("HTTP/1.1 200") && rest.contains("\"none\""), "{rest}");
    drop(idle);
}

#[test]
fn test_import_replaces_the_marks_on_the_dumps_the_sheet_showed() {
    let s = Sheet::new("import");
    verdicts::write(
        &s.work.join("verdicts.tsv"),
        &[
            v("nes", &s.a, "snap", &rep("2", 16), "ok", "", ""),
            v("nes", &s.a, "snap", &rep("3", 16), "bad", "story", ""),
            v("gb", &rep("ef", 20), "title", &rep("8", 16), "ok", "", ""),
        ],
    )
    .unwrap();
    let saved = s.work.join("saved.tsv");
    let lines = [
        verdicts::HEADER.to_string(),
        format!("# sheet: nes:{} nes:{}", s.a, s.b),
        v("nes", &s.a, "snap", &rep("2", 16), "best", "", "").line(),
        v("nes", &s.a, "snap", &rep("4", 16), "bad", "fade", "").line(),
        v("nes", &s.b, "title", "*", "none", "boot", "").line(),
    ];
    std::fs::write(&saved, lines.join("\n") + "\n").unwrap();
    let (code, out, _) = bin(&["verdicts", "import", saved.to_str().unwrap(), "--work", s.w()]);
    assert_eq!(code, 0);
    assert!(out.contains("3 read for 2 dumps (1 to keep, 1 bad, 1 none fit); 3 new or changed, 1 cleared"), "{out}");
    assert!(out.contains("the rules catch 1 of 1 bad takes and turn down 0 of 2 good ones"), "{out}");
    let mut got: Vec<(String, char, String)> = verdicts::read(&s.work.join("verdicts.tsv"))
        .unwrap()
        .into_iter()
        .map(|x| (x.sha1[..2].to_string(), x.take.chars().next().unwrap(), x.verdict))
        .collect();
    got.sort();
    let mut want: Vec<(String, char, String)> = [("ab", '2', "best"), ("ab", '4', "bad"), ("cd", '*', "none"), ("ef", '8', "ok")]
        .iter()
        .map(|(a, b, c)| (a.to_string(), *b, c.to_string()))
        .collect();
    want.sort();
    assert_eq!(got, want);
    assert_eq!(bin(&["verdicts", "check", s.work.join("verdicts.tsv").to_str().unwrap()]).0, 0);
}

#[test]
fn test_import_refuses_a_file_that_contradicts_itself() {
    let s = Sheet::new("contradicts");
    let saved = s.work.join("saved.tsv");
    let text = format!(
        "{}\n{}\n",
        v("nes", &s.a, "snap", &rep("2", 16), "best", "", "").line(),
        v("nes", &s.a, "snap", &rep("2", 16), "bad", "text", "").line()
    );
    std::fs::write(&saved, text).unwrap();
    let (code, _, err) = bin(&["verdicts", "import", saved.to_str().unwrap(), "--work", s.w()]);
    assert_eq!(code, 1);
    assert!(err.contains("best and bad on one take"), "{err}");
    assert!(!s.work.join("verdicts.tsv").exists());
}

#[test]
fn test_a_boot_mark_adds_its_screen_when_asked() {
    let s = Sheet::new("boot");
    let saved = s.work.join("saved.tsv");
    std::fs::write(&saved, v("nes", &s.a, "title", &rep("5", 16), "bad", "boot", "").line() + "\n").unwrap();
    let (_, out, _) = bin(&["verdicts", "import", saved.to_str().unwrap(), "--work", s.w()]);
    assert!(out.contains("1 take marked boot show a screen screens/nes.tsv doesn't know; run again with --screens add"), "{out}");
    assert!(!s.work.join("screens").join("nes.tsv").exists());
    bin(&["verdicts", "import", saved.to_str().unwrap(), "--work", s.w(), "--screens", "add"]);
    let known = verdicts::screens(&s.work, "nes");
    assert_eq!(known.iter().map(|(sig, _)| sig.clone()).collect::<Vec<_>>(), [screen()]);
    let mut facts = snap();
    facts["screen"] = screen().into();
    assert_eq!(takes::judge(&facts, "snap", &known), ["boot"]);
    let (_, out, _) = bin(&["verdicts", "import", saved.to_str().unwrap(), "--work", s.w(), "--screens", "add"]);
    assert!(!out.contains("added"), "{out}"); // known now: not added twice
    assert_eq!(verdicts::screens(&s.work, "nes").len(), 1);
}

#[test]
fn test_an_empty_work_folder_says_so() {
    let empty = tmp("empty");
    let (code, _, err) = bin(&["sheet", "--work", empty.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&empty);
    assert_eq!(code, 1);
    assert!(err.contains("no captures"), "{err}");
}

#[test]
fn test_the_lists_own_check() {
    let (a, b) = (rep("ab", 20), rep("cd", 20));
    let lines = [
        v("nes", &a, "snap", &rep("1", 16), "best", "", ""),
        v("nes", &a, "snap", &rep("1", 16), "bad", "text", ""),
        v("nes", &a, "snap", &rep("2", 16), "ok", "", ""),
        v("nes", &a, "snap", &rep("2", 16), "ok", "", ""),
        v("gb", &b, "title", "*", "none", "", ""),
    ];
    assert_eq!(
        verdicts::check(&lines, Some("nes")),
        [
            format!("best and bad on one take: nes {a} snap {}", rep("1", 16)),
            format!("two lines on one take: nes {a} snap {}", rep("2", 16)),
            format!("a gb line in the nes list: {b} title *"),
        ]
    );
    let every_other: Vec<Verdict> = lines.iter().step_by(2).cloned().collect();
    assert!(verdicts::check(&every_other, None).is_empty());
}

#[test]
fn test_verdicts_rerank_best_first_bad_out_none_clears_a_kind() {
    let (a, b) = (rep("ab", 20), rep("cd", 20));
    let report = json!({"system": "nes", "sha1": a,
        "takes": [kept("title", 1, 1), kept("snap", 2, 1), kept("snap", 3, 2), kept("snap", 4, 3)],
        "rejects": [turned("snap", 5, &["fade"], json!({})), turned("snap", 6, &["blank"], json!({}))]});
    let lines = [
        v("nes", &a, "snap", &rep("3", 16), "best", "", ""),
        v("nes", &a, "snap", &rep("2", 16), "bad", "story", ""),
        v("nes", &a, "snap", &rep("5", 16), "ok", "", ""),
        v("nes", &a, "title", "*", "none", "", ""),
        v("nes", &b, "snap", &rep("4", 16), "bad", "text", ""),
    ];
    let got: Vec<(String, char, u64)> = verdicts::ranked(&report, &lines)
        .iter()
        .map(|t| (t["kind"].as_str().unwrap().into(), t["take"].as_str().unwrap().chars().next().unwrap(), t["rank"].as_u64().unwrap()))
        .collect();
    assert_eq!(got, [("snap".into(), '3', 1), ("snap".into(), '4', 2), ("snap".into(), '5', 3)]);
    let firsts: Vec<char> = verdicts::ranked(&report, &[]).iter().map(|t| t["take"].as_str().unwrap().chars().next().unwrap()).collect();
    assert_eq!(firsts, ['1', '2', '3', '4']);
}

/// What the quick view's Done writes: places in order, and a gameplay take moved to the title.
#[test]
fn takes_in_the_order_given_and_moved_between_kinds() {
    let a = rep("ab", 20);
    let report = json!({"system": "nes", "sha1": a,
        "takes": [kept("title", 1, 1), kept("snap", 2, 1), kept("snap", 3, 2), kept("snap", 4, 3)],
        "rejects": [turned("snap", 5, &["fade"], json!({}))]});
    let lines = [
        v("nes", &a, "title", &rep("2", 16), "best", "", ""),
        v("nes", &a, "title", &rep("1", 16), "bad", "", ""),
        v("nes", &a, "snap", &rep("2", 16), "bad", "", ""),
        v("nes", &a, "snap", &rep("5", 16), "best", "", ""),
        v("nes", &a, "snap", &rep("4", 16), "ok", "", "@2"),
        v("nes", &a, "snap", &rep("3", 16), "ok", "", "#7 @3"),
    ];
    let got: Vec<(String, char, u64)> = verdicts::ranked(&report, &lines)
        .iter()
        .map(|t| (t["kind"].as_str().unwrap().into(), t["take"].as_str().unwrap().chars().next().unwrap(), t["rank"].as_u64().unwrap()))
        .collect();
    assert_eq!(got, [("title".into(), '2', 1), ("snap".into(), '5', 1), ("snap".into(), '4', 2), ("snap".into(), '3', 3)]);

    // Left out or moved says nothing of the rules, so replay judges neither.
    let work = tmp("moved");
    let path = work.join("takes").join("nes").join("ab").join(format!("{a}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, report.to_string()).unwrap();
    let r = verdicts::replay(&work, &lines[..3]);
    assert!([&r.caught, &r.missed, &r.wrong, &r.passed, &r.gone].iter().all(|l| l.is_empty()), "{r:?}");
    let _ = std::fs::remove_dir_all(&work);
}

/// test_takes.VerdictTest.test_replay_counts_catches_and_wrong_rejects.
#[test]
fn test_replay_counts_catches_and_wrong_rejects() {
    let work = tmp("replay");
    let sha1 = rep("ab", 20);
    let rep_path = work.join("takes").join("nes").join(&sha1[..2]).join(format!("{sha1}.json"));
    std::fs::create_dir_all(rep_path.parent().unwrap()).unwrap();
    let mut text = snap();
    text["glyphs"] = 50.into();
    text["filled"] = 60.into();
    let mut fade = snap();
    fade["fade"] = true.into();
    let r = json!({"takes": [{"kind": "snap", "take": rep("1", 16), "facts": snap()}, {"kind": "snap", "take": rep("2", 16), "facts": text}],
                   "rejects": [{"kind": "snap", "take": rep("3", 16), "facts": fade}]});
    std::fs::write(&rep_path, r.to_string()).unwrap();
    let lines = [
        format!("nes\t{sha1}\tsnap\t{}\tok\t\t\t2026-12-15", rep("1", 16)),
        format!("nes\t{sha1}\tsnap\t{}\tbad\ttext\t#4\t2026-12-15", rep("2", 16)),
        format!("nes\t{sha1}\tsnap\t{}\tok\t\t\t2026-12-15", rep("3", 16)),
        format!("nes\t{sha1}\ttitle\t*\tnone\tboot\t\t2026-12-15"),
        format!("nes\t{}\tsnap\t{}\tbad\tstory\t\t2026-12-15", rep("cd", 20), rep("4", 16)),
    ];
    let path = work.join("verdicts.tsv");
    std::fs::write(&path, format!("# Picture Disc verdicts, format 1\n{}\n", lines.join("\n"))).unwrap();
    let r = verdicts::replay(&work, &verdicts::read(&path).unwrap());
    let first = |l: &[(Verdict, Vec<&str>)]| l.iter().map(|(v, _)| v.take.chars().next().unwrap()).collect::<Vec<_>>();
    assert_eq!(first(&r.caught), ['2']);
    assert_eq!(first(&r.passed), ['1']);
    assert_eq!(r.wrong.iter().map(|(v, why)| (v.take.chars().next().unwrap(), why.clone())).collect::<Vec<_>>(), [('3', vec!["fade"])]);
    assert_eq!(first(&r.gone), ['4']);
    let (code, out, _) = bin(&["verdicts", "replay", "--work", work.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("verdicts: the rules catch 1 of 1 bad takes and turn down 1 of 2 good ones; 1 takes have no report\n"),
        "{out}"
    );
    assert!(out.contains(&format!("  good, turned down (fade): nes {sha1} snap {}", rep("3", 16))), "{out}");
    let _ = std::fs::remove_dir_all(&work);
}

// -- publishing ----------------------------------------------------------------------

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccc";
/// B's sha1 without its iNES header.
const BARE: &str = "dddddddddddddddddddddddddddddddddddddddd";

fn picture(n: u32, width: u32, height: u32) -> Vec<u32> {
    (0..width * height).map(|i| (n.wrapping_mul(0x10101) + (i % 7) * 0x20) & 0xFFFFFF).collect()
}

/// A work folder with reports, PNGs, lists and verdicts, and a scratch masters beside it.
struct Work {
    root: PathBuf,
    work: PathBuf,
    repo: PathBuf,
    n: std::cell::Cell<u32>,
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Default)]
struct Dump<'a> {
    rejects: &'a [&'a str],
    commit: Option<&'a str>,
    credit: Option<&'a str>,
    no_png: bool,
}

impl Work {
    fn new(name: &str) -> Work {
        let root = tmp(&format!("publish-{name}"));
        let (work, repo) = (root.join("work"), root.join("masters"));
        for d in ["data", "frames", "verdicts"] {
            std::fs::create_dir_all(repo.join(d)).unwrap();
            std::fs::write(repo.join(d).join(".gitkeep"), "").unwrap();
        }
        std::fs::write(repo.join("README.md"), format!("# Masters\n\n{FAIR_USE}")).unwrap();
        std::fs::write(repo.join("withdrawn.tsv"), WITHDRAWN_HEADER).unwrap();
        Work { root, work, repo, n: 0.into() }
    }

    /// A captured dump: `kept` and `rejects` are kinds; returns take ids by "<kind><n>".
    fn dump(&self, system: &str, sha1: &str, kept: &[&str], o: Dump) -> HashMap<String, String> {
        let core = systems::get(system).unwrap().core;
        let commit = o.commit.map_or_else(|| cores::pins()[core].commit.clone(), String::from);
        let mut recipe = json!({"runner": run::RUNNER, "core": core, "core_commit": commit, "options": {}, "inputs": [], "bios": null});
        // Made by the core at its pin, patches that change frames and all.
        let pins = cores::pins();
        let patches: Vec<Value> =
            pins[core].patches.iter().filter(|p| p.changes_frames).map(|p| json!({"name": p.name(), "sha256": p.sha256[..12]})).collect();
        if !patches.is_empty() {
            recipe["core_patches"] = patches.into();
        }
        let mut report = json!({"ok": true, "system": system, "sha1": sha1, "name": "secret file name.nes",
                                "recipe": recipe, "recipe_id": run::recipe_id(&recipe).unwrap(), "takes": [], "rejects": []});
        let mut ids = HashMap::new();
        let mut ranks: HashMap<&str, u32> = HashMap::new();
        for (i, kind) in kept.iter().chain(o.rejects).enumerate() {
            self.n.set(self.n.get() + 1);
            let (w, h) = if system == "gb" || system == "gbc" { (160, 144) } else { (256, 240) };
            let px = picture(self.n.get(), w, h);
            let take = pixels::take_id(w, h, &px);
            let mut row = json!({"kind": kind, "frame": 60 * self.n.get(), "line": "played", "take": take, "facts": {}});
            if i < kept.len() {
                let r = ranks.entry(kind).or_insert(0);
                *r += 1;
                row["rank"] = (*r).into();
                ids.insert(format!("{kind}{r}"), take.clone());
                report["takes"].as_array_mut().unwrap().push(row);
            } else {
                row["reason"] = "text".into();
                row["reasons"] = json!(["text"]);
                ids.insert(format!("reject-{kind}"), take.clone());
                report["rejects"].as_array_mut().unwrap().push(row);
            }
            if !o.no_png {
                let out = self.work.join("frames").join(system).join(sha1).join(format!("{take}.png"));
                std::fs::create_dir_all(out.parent().unwrap()).unwrap();
                let credit = o.credit.map_or_else(|| pixels::credit(system, sha1), String::from);
                std::fs::write(out, pixels::png(w, h, &px, Some(&credit)).unwrap()).unwrap();
            }
        }
        batch::save_report(&self.work, &report).unwrap();
        ids
    }

    fn listed(&self, system: &str, lst: &str, hashes: &[&str]) {
        let mut sorted: Vec<String> = hashes.iter().map(|h| h.to_string()).collect();
        sorted.sort();
        lists::write(&lists::kept(&self.work, lst, systems::get(system).unwrap().lists[0]), "test", &rep("0", 40), &sorted, lists::HEADER)
            .unwrap();
    }

    /// A verdict in masters (under Liner Notes' id, as publish writes them) or the work folder's list.
    #[allow(clippy::too_many_arguments)]
    fn verdict(&self, system: &str, sha1: &str, kind: &str, take: &str, verdict: &str, reason: &str, r: &str, repo: bool) {
        let lid = if repo { systems::liner_notes_id(system) } else { system };
        let path = if repo { self.repo.join("verdicts").join(format!("{lid}.tsv")) } else { self.work.join("verdicts.tsv") };
        let old = if path.is_file() { verdicts::read(&path).unwrap() } else { Vec::new() };
        let new = v(lid, sha1, kind, take, verdict, reason, r);
        verdicts::write(&path, &verdicts::merge(&old, &[new], &Default::default())).unwrap();
    }

    fn ok(&self, system: &str, sha1: &str, kind: &str, take: &str) {
        self.verdict(system, sha1, kind, take, "ok", "", "", true);
    }

    fn withdraw(&self, system: &str, key: &str, kind: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(self.repo.join("withdrawn.tsv")).unwrap();
        writeln!(f, "{kind}\t{system}\t{key}\t{DAY}\t#9\ta test").unwrap();
    }

    fn publish(&self) -> Result<Published, Error> {
        publish::build(&self.work, Some(&self.repo), &[], false, None, DAY)
    }

    fn manifest(&self, lid: &str) -> Vec<BTreeMap<String, String>> {
        let text = std::fs::read_to_string(self.repo.join("frames").join(format!("{lid}.tsv"))).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next().unwrap(), publish::manifest_header());
        lines.map(|l| publish::MANIFEST.iter().map(|k| k.to_string()).zip(l.split('\t').map(String::from)).collect()).collect()
    }

    fn pngs(&self) -> Vec<String> {
        let mut out = Vec::new();
        walk(&self.repo.join("frames"), &mut out);
        let mut rel: Vec<String> = out
            .into_iter()
            .filter(|p| p.extension().is_some_and(|x| x == "png"))
            .map(|p| p.strip_prefix(self.repo.join("frames")).unwrap().to_string_lossy().into_owned())
            .collect();
        rel.sort();
        rel
    }

    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = Vec::new();
        walk(&self.repo, &mut out);
        out.into_iter().filter(|p| p.is_file()).map(|p| (p.clone(), std::fs::read(&p).unwrap())).collect()
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        }
        out.push(p);
    }
}

struct Set {
    w: Work,
    a: HashMap<String, String>,
    b: HashMap<String, String>,
    c: HashMap<String, String>,
}

/// test_publish.PublishTest.setUp.
fn set(name: &str) -> Set {
    let w = Work::new(name);
    let a = w.dump("nes", A, &["title", "snap", "snap", "snap"], Dump { rejects: &["snap"], ..Dump::default() });
    let b = w.dump("nes", B, &["title", "snap"], Dump::default());
    let c = w.dump("gb", C, &["title", "snap"], Dump::default());
    w.listed("nes", "no-intro", &[A, BARE]);
    w.listed("gb", "tosec", &[C]);
    let hashes = json!({"path": "/lib/b.nes", "size": 1, "mtime": 1, "want": "", "sha1": B, "system": "nes",
                        "headerless": BARE, "bytes": 1, "error": null});
    std::fs::write(w.work.join("hashes.jsonl"), format!("{hashes}\n")).unwrap();
    for (sha1, ids, system) in [(A, &a, "nes"), (B, &b, "nes"), (C, &c, "gb")] {
        let mut keys: Vec<&String> = ids.keys().collect();
        keys.sort();
        for key in keys.into_iter().filter(|k| !k.starts_with("reject")) {
            w.ok(system, sha1, key.trim_end_matches(char::is_numeric), &ids[key]);
        }
    }
    Set { w, a, b, c }
}

fn hashes_line(sha1: &str, keys: &[&str]) -> String {
    json!({"path": format!("/lib/{}", &sha1[..2]), "size": 1, "mtime": 1, "want": "dos", "sha1": sha1,
           "system": "dos", "headerless": null, "bytes": 1, "error": null, "programs": keys})
    .to_string()
        + "\n"
}

fn refused(p: &Published, r: [&str; 5]) -> bool {
    p.refused.contains(&r.map(String::from))
}

#[test]
fn test_frames_manifest_and_verdicts_in_masters() {
    let s = set("masters");
    let w = &s.w;
    let p = w.publish().unwrap();
    let mut top: Vec<String> =
        std::fs::read_dir(w.repo.join("frames")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    top.sort();
    assert_eq!(top, [".gitkeep", "gb", "gb.tsv", "nes", "nes.tsv"]);
    let rows: Vec<BTreeMap<String, String>> = w.manifest("gb").into_iter().chain(w.manifest("nes")).collect();
    let got: Vec<(&str, &str, &str, &str)> =
        rows.iter().map(|r| (r["system"].as_str(), r["sha1"].as_str(), r["kind"].as_str(), r["rank"].as_str())).collect();
    assert_eq!(
        got,
        [
            ("gb", C, "title", "1"),
            ("gb", C, "snap", "1"),
            ("nes", A, "title", "1"),
            ("nes", A, "snap", "1"),
            ("nes", A, "snap", "2"),
            ("nes", A, "snap", "3"),
            ("nes", B, "title", "1"),
            ("nes", B, "snap", "1"),
        ]
    );
    let b = rows.iter().find(|r| r["sha1"] == B).unwrap();
    assert_eq!(b["list"], "no-intro"); // by its headerless sha1
    assert_eq!((b["width"].as_str(), b["height"].as_str(), b["by"].as_str()), ("256", "240", "owner"));
    let mut want: Vec<String> = rows.iter().map(|r| format!("{}/{}/{}.png", r["system"], r["sha1"], r["take"])).collect();
    want.sort();
    assert_eq!(w.pngs(), want);
    for r in &rows {
        let data = std::fs::read(w.repo.join("frames").join(&r["system"]).join(&r["sha1"]).join(format!("{}.png", r["take"]))).unwrap();
        assert_eq!(
            data,
            std::fs::read(w.work.join("frames").join(&r["system"]).join(&r["sha1"]).join(format!("{}.png", r["take"]))).unwrap()
        );
        use sha2::Digest;
        assert_eq!((pixels::hex(&sha2::Sha256::digest(&data)), data.len().to_string()), (r["sha256"].clone(), r["bytes"].clone()));
    }
    assert!(!std::fs::read_to_string(w.repo.join("frames").join("nes.tsv")).unwrap().contains("secret file name"));
    assert_eq!(p.added.len(), 8);
    assert_eq!(p.verdicts, 8);
    assert_eq!(verdicts::read(&w.repo.join("verdicts").join("nes.tsv")).unwrap().len(), 6);
    assert!(w.work.join("refused.tsv").is_file());
}

#[test]
fn test_again_changes_nothing() {
    let s = set("again");
    s.w.publish().unwrap();
    let before = s.w.files();
    let p = s.w.publish().unwrap();
    assert!(p.added.is_empty() && p.removed.is_empty());
    assert_eq!(s.w.files(), before);
}

#[test]
fn test_zx_is_zxspectrum_in_masters() {
    let s = set("zx");
    let (w, z) = (&s.w, rep("e1", 20));
    let ids = w.dump("zx", &z, &["title", "snap"], Dump::default());
    w.listed("zx", "tosec", &[&z]);
    w.ok("zx", &z, "title", &ids["title1"]);
    w.verdict("zx", &z, "snap", &ids["snap1"], "best", "", "", false);
    w.publish().unwrap();
    let got: Vec<(String, String)> = w.manifest("zxspectrum").into_iter().map(|r| (r["system"].clone(), r["take"].clone())).collect();
    assert_eq!(got, [("zxspectrum".into(), ids["title1"].clone()), ("zxspectrum".into(), ids["snap1"].clone())]);
    assert!(!w.repo.join("frames").join("zx.tsv").exists());
    let png = std::fs::read(w.repo.join("frames").join("zxspectrum").join(&z).join(format!("{}.png", ids["title1"]))).unwrap();
    assert_eq!(publish::png_info(&png).unwrap().2, Some(pixels::credit("zx", &z)));
    let marks: std::collections::BTreeSet<(String, String)> =
        verdicts::read(&w.repo.join("verdicts").join("zxspectrum.tsv")).unwrap().into_iter().map(|v| (v.system, v.verdict)).collect();
    assert_eq!(marks, [("zxspectrum".to_string(), "best".to_string()), ("zxspectrum".into(), "ok".into())].into());
    w.withdraw("zxspectrum", &format!("{z}/{}", ids["snap1"]), "frame");
    let p = w.publish().unwrap(); // masters' verdicts read back under zx; the log's zxspectrum line holds
    assert_eq!(w.manifest("zxspectrum").into_iter().map(|r| r["take"].clone()).collect::<Vec<_>>(), [ids["title1"].clone()]);
    assert!(refused(&p, ["zx", &z, "snap", &ids["snap1"], "withdrawn"]));
}

#[test]
fn test_removes_what_no_longer_passes() {
    let s = set("removes");
    let w = &s.w;
    w.publish().unwrap();
    w.verdict("nes", B, "snap", &s.b["snap1"], "bad", "story", "", true);
    w.verdict("gb", C, "title", &s.c["title1"], "bad", "boot", "", true);
    w.verdict("gb", C, "snap", &s.c["snap1"], "bad", "text", "", true);
    let p = w.publish().unwrap();
    let mut removed = p.removed.clone();
    removed.sort();
    let mut want = vec![
        format!("frames/nes/{B}/{}.png", s.b["snap1"]),
        format!("frames/gb/{C}/{}.png", s.c["title1"]),
        format!("frames/gb/{C}/{}.png", s.c["snap1"]),
    ];
    want.sort();
    assert_eq!(removed, want);
    assert!(!w.repo.join("frames").join("gb").exists()); // no take left: folder and manifest go
    assert!(!w.repo.join("frames").join("gb.tsv").exists());
    assert!(w.repo.join("verdicts").join("gb.tsv").is_file()); // the marks stay
    assert!(!std::fs::read_to_string(w.repo.join("frames").join("nes.tsv")).unwrap().contains(&s.b["snap1"]));
}

#[test]
fn test_only_the_systems_asked_for() {
    let s = set("only");
    let w = &s.w;
    publish::build(&w.work, Some(&w.repo), &["gb".to_string()], false, None, DAY).unwrap();
    assert_eq!(w.pngs().iter().map(|p| p.split('/').next().unwrap()).collect::<Vec<_>>(), ["gb", "gb"]);
    assert!(!w.repo.join("frames").join("nes.tsv").exists());
    assert!(w.repo.join("verdicts").join("nes.tsv").is_file()); // left as it was
}

#[test]
fn test_a_dos_game_named_by_its_program() {
    let s = set("dosnamed");
    let (w, named, other) = (&s.w, rep("d1", 20), rep("d2", 20));
    let ids = w.dump("dos", &named, &["title"], Dump::default());
    w.dump("dos", &other, &["title"], Dump::default());
    lists::write(
        &lists::kept(&w.work, lists::PROGRAMS, "DOS"),
        "DOS.dat",
        &rep("0", 40),
        &["2d4f4a0a:249856".to_string()],
        lists::PROGRAM_HEADER,
    )
    .unwrap();
    let mut h = std::fs::read_to_string(w.work.join("hashes.jsonl")).unwrap();
    h += &hashes_line(&named, &["00000000:1", "2d4f4a0a:249856"]);
    h += &hashes_line(&other, &["11111111:2"]);
    std::fs::write(w.work.join("hashes.jsonl"), h).unwrap();
    w.ok("dos", &named, "title", &ids["title1"]);
    let p = w.publish().unwrap();
    assert_eq!(
        w.manifest("dos").into_iter().map(|r| (r["sha1"].clone(), r["list"].clone())).collect::<Vec<_>>(),
        [(named, "libretro-dos".to_string())]
    );
    assert!(refused(&p, ["dos", &other, "*", "*", "unlisted"]));
}

#[test]
fn test_a_dos_game_withdrawn_by_its_program() {
    let s = set("doswithdrawn");
    let w = &s.w;
    let (one, two, other) = (rep("d1", 20), rep("d2", 20), rep("d3", 20));
    lists::write(
        &lists::kept(&w.work, lists::PROGRAMS, "DOS"),
        "DOS.dat",
        &rep("0", 40),
        &["2d4f4a0a:249856".to_string(), "33333333:3".to_string()],
        lists::PROGRAM_HEADER,
    )
    .unwrap();
    let mut h = std::fs::read_to_string(w.work.join("hashes.jsonl")).unwrap();
    for (sha1, keys) in [(&one, &["00000000:1", "2d4f4a0a:249856"][..]), (&two, &["2d4f4a0a:249856"]), (&other, &["33333333:3"])] {
        let ids = w.dump("dos", sha1, &["title"], Dump::default());
        w.ok("dos", sha1, "title", &ids["title1"]);
        h += &hashes_line(sha1, keys);
    }
    std::fs::write(w.work.join("hashes.jsonl"), h).unwrap();
    w.withdraw("dos", "program:2d4f4a0a:249856", "frame");
    w.withdraw("", &two, "frame");
    let p = w.publish().unwrap();
    assert_eq!(w.manifest("dos").into_iter().map(|r| r["sha1"].clone()).collect::<Vec<_>>(), [other]);
    assert!(refused(&p, ["dos", &one, "*", "*", "withdrawn"]));
    assert!(refused(&p, ["dos", &two, "*", "*", "withdrawn"]));
}

#[test]
fn test_refuses_what_may_not_go_in() {
    let s = set("refuses");
    let w = &s.w;
    let (ee, ef, fa, fb) = (rep("ee", 20), rep("ef", 20), rep("fa", 20), rep("fb", 20));
    let d = w.dump("nes", &ee, &["title"], Dump::default()); // unlisted
    let e = w.dump("nes", &ef, &["title"], Dump { commit: Some(&rep("1", 40)), ..Dump::default() }); // a core not at its pin
    let f = w.dump("nes", &fa, &["title"], Dump { no_png: true, ..Dump::default() }); // no PNG
    let g = w.dump("nes", &fb, &["title"], Dump { credit: Some("someone else's"), ..Dump::default() });
    w.listed("nes", "no-intro", &[A, BARE, &ef, &fa, &fb]);
    for (sha1, ids) in [(&ee, &d), (&ef, &e), (&fa, &f), (&fb, &g)] {
        w.ok("nes", sha1, "title", &ids["title1"]);
    }
    w.verdict("nes", A, "snap", &s.a["snap2"], "bad", "story", "", true); // replaces its ok
    w.verdict("nes", A, "snap", &s.a["snap3"], "ok", "", "", false); // the work folder's list over masters'
    w.verdict("gb", C, "snap", "*", "none", "wrong", "#4", true);
    let nes = w.repo.join("verdicts").join("nes.tsv");
    let kept: Vec<String> =
        std::fs::read_to_string(&nes).unwrap().lines().filter(|l| !l.contains(&s.a["snap1"])).map(String::from).collect();
    std::fs::write(&nes, kept.join("\n") + "\n").unwrap(); // snap1 not reviewed
    w.withdraw("nes", &format!("{A}/{}", s.a["title1"]), "frame");
    let p = w.publish().unwrap();
    let why: HashMap<(String, String), String> = p.refused.iter().map(|r| ((r[1].clone(), r[3].clone()), r[4].clone())).collect();
    let is = |sha1: &str, take: &str, reason: &str| assert_eq!(why[&(sha1.to_string(), take.to_string())], reason, "{sha1} {take}");
    is(&ee, "*", "unlisted");
    is(&ef, "*", "unpinned");
    is(&fa, &f["title1"], "no frame");
    is(&fb, &g["title1"], "credit");
    is(A, &s.a["snap2"], "verdict");
    is(A, &s.a["snap1"], "unreviewed");
    is(A, &s.a["title1"], "withdrawn");
    is(C, &s.c["snap1"], "verdict");
    let rows = w.manifest("nes");
    let a_rows: Vec<(String, String, String)> =
        rows.iter().filter(|r| r["sha1"] == A).map(|r| (r["kind"].clone(), r["rank"].clone(), r["take"].clone())).collect();
    assert_eq!(a_rows, [("snap".to_string(), "1".to_string(), s.a["snap3"].clone())]); // ranked again from 1
    assert!(!w.manifest("gb").iter().any(|r| r["sha1"] == C && r["kind"] == "snap"));
    let mut file: Vec<String> = std::fs::read_to_string(w.work.join("refused.tsv")).unwrap().lines().skip(1).map(String::from).collect();
    file.sort();
    let mut mine: Vec<String> = p.refused.iter().map(|r| r.join("\t")).collect();
    mine.sort();
    assert_eq!(file, mine);
    let marks: HashMap<String, String> =
        verdicts::read(&nes).unwrap().into_iter().filter(|v| v.sha1 == A).map(|v| (v.take, v.verdict)).collect();
    assert_eq!(marks[&s.a["snap3"]], "ok"); // the work folder's mark went into masters
}

#[test]
fn test_each_take_names_the_recipe_that_reaches_it() {
    let s = set("recipes");
    let w = &s.w;
    let ab = rep("ab", 20);
    let ids = w.dump("nes", &ab, &["title", "title", "snap"], Dump::default());
    let path = w.work.join("takes").join("nes").join("ab").join(format!("{ab}.json"));
    let mut r: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    r["recipe"]["inputs"] = json!([[61, "start", 6], [70, "right", 30]]);
    r["recipe_id"] = run::recipe_id(&r["recipe"]).unwrap().into();
    r["takes"][0]["line"] = "landing".into(); // the screen Start led to from the title
    r["takes"][0]["frame"] = 210.into();
    r["takes"][1]["line"] = "boot".into(); // the untouched boot, before any press
    r["takes"][1]["frame"] = 48.into();
    r["lines"] = json!({"boot": [], "landing": [[61, "start", 6]]});
    std::fs::write(&path, r.to_string()).unwrap();
    w.listed("nes", "no-intro", &[A, BARE, &ab]);
    for (kind, take) in [("title", &ids["title1"]), ("title", &ids["title2"]), ("snap", &ids["snap1"])] {
        w.ok("nes", &ab, kind, take);
    }
    let p = w.publish().unwrap();
    let rows: HashMap<&str, &publish::Row> = p.rows.iter().filter(|t| t.sha1 == ab).map(|t| (t.take.as_str(), t)).collect();
    assert_eq!(p.recipes[&rows[ids["title1"].as_str()].recipe]["inputs"], json!([[61, "start", 6]]));
    assert_eq!(rows[ids["title2"].as_str()].recipe, r["recipe_id"].as_str().unwrap());
    assert_eq!(rows[ids["snap1"].as_str()].recipe, r["recipe_id"].as_str().unwrap());
    r.as_object_mut().unwrap().remove("lines"); // captured before reports kept each line's presses
    std::fs::write(&path, r.to_string()).unwrap();
    let p = w.publish().unwrap();
    assert!(refused(&p, ["nes", &ab, "title", &ids["title1"], "no line"]));
    assert!(p.rows.iter().any(|t| t.take == ids["title2"]));
}

#[test]
fn test_withdrawn_by_dump_and_headerless_sha1() {
    let s = set("headerless");
    s.w.withdraw("nes", A, "frame");
    s.w.withdraw("nes", BARE, "frame"); // B's file has another header; its headerless sha1 matches
    let p = s.w.publish().unwrap();
    assert!(p.rows.iter().all(|r| r.sha1 == C));
    let mut why: Vec<(String, String)> = p.refused.iter().map(|r| (r[1].clone(), r[4].clone())).collect();
    why.sort();
    assert_eq!(why, [(A.to_string(), "withdrawn".to_string()), (B.to_string(), "withdrawn".to_string())]);
    assert!(!s.w.repo.join("frames").join("nes").exists());
}

#[test]
fn test_other_kinds_and_systems_leave_frames_alone() {
    let s = set("kinds");
    s.w.withdraw("", "Some Title", "article");
    s.w.withdraw("gb", A, "frame"); // A is a NES dump
    assert_eq!(s.w.publish().unwrap().rows.len(), 8);
}

#[test]
fn test_best_first_and_a_reject_brought_back() {
    let s = set("best");
    let w = &s.w;
    w.verdict("nes", A, "snap", &s.a["snap3"], "best", "", "", true);
    w.ok("nes", A, "snap", &s.a["reject-snap"]);
    w.publish().unwrap();
    let rows: Vec<BTreeMap<String, String>> = w.manifest("nes").into_iter().filter(|r| r["sha1"] == A && r["kind"] == "snap").collect();
    assert_eq!(
        rows.iter().map(|r| r["take"].clone()).collect::<Vec<_>>(),
        [&s.a["snap3"], &s.a["snap1"], &s.a["snap2"], &s.a["reject-snap"]].map(String::clone)
    );
    assert_eq!(rows.iter().map(|r| r["rank"].as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4"]);
}

#[test]
fn test_needs_the_fair_use_framing() {
    let s = set("fairuse");
    let w = &s.w;
    std::fs::write(w.repo.join("README.md"), "# Masters\n\nNothing about fair use here.\n").unwrap();
    assert!(matches!(w.publish(), Err(Error::Refused(e)) if e.contains("Fair use")));
    std::fs::write(w.repo.join("README.md"), format!("# Masters\n\n{}", FAIR_USE.replace("commercial use", "selling"))).unwrap();
    assert!(matches!(w.publish(), Err(Error::Refused(e)) if e.contains("not for commercial use")));
    assert!(w.pngs().is_empty());
    assert_eq!(publish::framing(&w.repo.join("nowhere")), ["masters has no README.md"]);
}

#[test]
fn test_needs_masters() {
    let s = set("needs");
    std::fs::remove_file(s.w.repo.join("withdrawn.tsv")).unwrap();
    assert!(matches!(s.w.publish(), Err(Error::Value(e)) if e.contains("isn't a masters checkout")));
    assert!(matches!(publish::build(&s.w.work, None, &[], false, None, DAY), Err(Error::Value(e)) if e.contains("--repo")));
}

#[test]
fn test_a_bad_log_stops_it() {
    let s = set("badlog");
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(s.w.repo.join("withdrawn.tsv")).unwrap();
    writeln!(f, "frame\tnes\t{A}\t{DAY}\t#9").unwrap(); // no why
    assert!(matches!(s.w.publish(), Err(Error::Value(_))));
    assert!(s.w.pngs().is_empty());
}

#[test]
fn test_own_takes_unlisted_and_unreviewed_and_leaves_masters_alone() {
    let s = set("own");
    let d = s.w.dump("nes", &rep("ee", 20), &["title"], Dump::default());
    let out = s.w.root.join("own");
    let p = publish::build(&s.w.work, Some(&s.w.repo), &[], true, Some(&out), DAY).unwrap();
    let text = std::fs::read_to_string(out.join("index.tsv")).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next().unwrap(), publish::index_header());
    let rows: Vec<BTreeMap<&str, &str>> = lines.map(|l| publish::INDEX.iter().copied().zip(l.split('\t')).collect()).collect();
    assert!(rows.iter().any(|r| r["sha1"] == rep("ee", 20) && r["list"] == "unlisted" && r["take"] == d["title1"]));
    for r in &rows {
        assert!(out.join(r["system"]).join(r["sha1"]).join(format!("{}.png", r["take"])).is_file());
    }
    assert!(out.join(publish::OWN).is_file());
    assert!(s.w.pngs().is_empty());
    assert_eq!(p.added.len(), rows.len());
}

#[test]
fn test_cli() {
    let s = set("cli");
    let (work, repo) = (s.w.work.to_str().unwrap(), s.w.repo.to_str().unwrap());
    let (code, out, _) = bin(&["publish", "--work", work, "--repo", repo, "--day", DAY]);
    assert_eq!(code, 0);
    assert!(out.contains("8 takes of 3 dumps"), "{out}");
    assert!(out.contains("commit and push masters"), "{out}");
    std::fs::write(s.w.repo.join("README.md"), "# Masters\n").unwrap();
    let (code, _, err) = bin(&["publish", "--work", work, "--repo", repo]);
    assert_eq!(code, 1);
    assert!(err.contains("Fair use"), "{err}");
}

/// Liner Notes' `press check-masters`, which masters' check.yml runs on every push, reads what
/// publish wrote, and fails once the log withdraws a frame that is still there.
#[test]
fn test_masters_check_passes() {
    let liner = std::env::var_os("LINER_NOTES")
        .map_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../liner-notes")), PathBuf::from);
    if !liner.join("linernotes").join("masters.py").is_file() {
        eprintln!("skipped: no liner-notes checkout beside this one (or LINER_NOTES)");
        return;
    }
    let s = set("lncheck");
    let w = &s.w;
    let e1 = rep("e1", 20);
    w.dump("zx", &e1, &["title"], Dump::default());
    w.listed("zx", "tosec", &[&e1]);
    w.verdict("zx", &e1, "title", "*", "none", "boot", "", true);
    w.publish().unwrap();
    let check = || {
        Command::new("python3")
            .args(["-m", "linernotes", "press", "check-masters", w.repo.to_str().unwrap()])
            .current_dir(&liner)
            .env("LINER_NOTES_DATA", w.root.join("ln-data"))
            .output()
            .unwrap()
    };
    let done = check();
    assert!(done.status.success(), "{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    w.withdraw("nes", &format!("{A}/{}", s.a["title1"]), "frame");
    let done = check();
    assert!(!done.status.success());
    assert!(format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)).contains("withdrawn"));
}

// -- the takedown log ---------------------------------------------------------------------

fn games_dat() -> Vec<u8> {
    let (a, bare, c, b) = (A.to_uppercase(), BARE.to_uppercase(), C.to_uppercase(), B.to_uppercase());
    format!(
        "clrmamepro (\n\tname \"Nintendo - Nintendo Entertainment System\"\n)\n\ngame (\n\tname \"Rocket Moth (USA)\"\n\
         \trom ( name \"Rocket Moth (USA).nes\" size 16 crc 0 sha1 {a} )\n)\ngame (\n\tname \"Rocket Moth (USA)\"\n\
         \trom ( name \"Rocket Moth (USA).unh\" size 16 crc 0 sha1 {bare} )\n)\ngame (\n\tname \"Rocket Moth (Europe) (Rev 1)\"\n\
         \trom ( name \"Rocket Moth (Europe) (Rev 1).nes\" size 16 crc 0 sha1 {c} )\n)\ngame (\n\tname \"Rocket Moth II (USA)\"\n\
         \trom ( name \"Rocket Moth II (USA).nes\" size 16 crc 0 sha1 {b} )\n)\n"
    )
    .into_bytes()
}

const DOS_DAT: &[u8] = b"clrmamepro (\n\tname \"DOS\"\n)\n\ngame (\n\tname \"Rocket Moth, The\"\n\treleaseyear \"1991\"\n\tdeveloper \"Moth Works\"\n\
\trom ( name \"MOTH.EXE\" size 4096 crc 0A0B0C0D )\n)\n\ngame (\n\tname \"Rocket Moth, The (Shareware)\"\n\trom ( name \"Disk1.ima\" size 368640 crc 05B94499 )\n)\n\n\
game (\n\tname \"Rocket Moth, The\"\n\treleaseyear \"1992\"\n\tdeveloper \"Moth Works\"\n\trom ( name \"MOTH.COM\" size 512 crc FFFF0001 )\n)\n\n\
game (\n\tname \"Rocket Moth II\"\n\trom ( name \"MOTH2.EXE\" size 9000 crc 12345678 )\n)\n";

fn log(dir: &Path, text: &str) -> PathBuf {
    let p = dir.join("withdrawn.tsv");
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn test_every_dump_of_a_game() {
    let (lines, names) = takedowns::game_lines(&[games_dat()], "nes", "rocket moth", "#12", DAY);
    let got: Vec<(&str, &str, &str)> = lines.iter().map(|t| (t.kind.as_str(), t.system.as_str(), t.key.as_str())).collect();
    assert_eq!(got, [("frame", "nes", A), ("frame", "nes", BARE), ("frame", "nes", C)]);
    assert_eq!(names, ["Rocket Moth (Europe) (Rev 1)", "Rocket Moth (USA)"]);
    assert!(lines.iter().all(|t| !t.line().contains("Rocket"))); // IDs only in the log
}

#[test]
fn test_no_match_suggests() {
    let (lines, near) = takedowns::game_lines(&[games_dat()], "nes", "moth", "#12", DAY);
    assert!(lines.is_empty());
    assert_eq!(near, ["Rocket Moth", "Rocket Moth II"]);
}

#[test]
fn test_a_spectrum_line_names_liner_notes_id() {
    let dat = String::from_utf8(games_dat()).unwrap().replace(".nes", ".tzx").into_bytes();
    let (lines, _) = takedowns::game_lines(&[dat], "zx", "rocket moth", "#12", DAY);
    assert!(!lines.is_empty() && lines.iter().all(|t| t.system == "zxspectrum"));
}

#[test]
fn test_log_parses_and_checks() {
    let dir = tmp("log");
    let p = log(
        &dir,
        &format!(
            "{WITHDRAWN_HEADER}frame\tnes\t{A}\t{DAY}\t#1\tthe holder, by mail\nframe\tgb\t{C}/{}\t{DAY}\tmail\t\nframe\t\t{}\t{DAY}\t#2\tevery system\n\
             article\t\tSome Title\t{DAY}\t#3\twhy\ndump\tsnes\t{A}\t{DAY}\t#4\twhy\n",
            rep("1", 16),
            B.to_uppercase()
        ),
    );
    let lines = takedowns::read(&p).unwrap();
    assert!(takedowns::check(&lines).is_empty());
    let gone = Gone::new(&lines);
    assert!(gone.dump("nes", &[None, Some(A)], &[]));
    assert!(gone.take("gb", C, &rep("1", 16)));
    assert!(!gone.dump("gb", &[Some(A)], &[]));
    assert!(gone.dump("c64", &[Some(B)], &[])); // no system: every one, and lower case
    assert!(!gone.dump("nes", &[Some(&rep("ee", 20))], &[]));
    let twice: Vec<_> = lines.iter().chain(&lines[..1]).cloned().collect();
    assert_eq!(takedowns::check(&twice).len(), 1);
    for bad in [
        format!("frame\tnes\t{A}\t{DAY}\t#1"),
        format!("frame\tnes\t{}\t{DAY}\t#1\twhy", &A[..39]),
        format!("frame\tnes\t{A}/{}\t{DAY}\t#1\twhy", rep("1", 15)),
        format!("frame\tnes\t{A}\tsoon\t#1\twhy"),
        format!("poster\tnes\t{A}\t{DAY}\t#1\twhy"),
        format!("frame\tNES\t{A}\t{DAY}\t#1\twhy"),
    ] {
        log(&dir, &(bad.clone() + "\n"));
        assert!(takedowns::read(&p).is_err(), "{bad}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_the_command_checks_a_log() {
    let dir = tmp("logcmd");
    let p = log(&dir, &format!("frame\tnes\t{A}\t{DAY}\t#1\twhy\nframe\tnes\t{A}\t{DAY}\t#1\twhy\n"));
    let (code, _, err) = bin(&["takedown", "--check", p.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 1);
    assert!(err.contains("listed twice"), "{err}");
}

#[test]
fn test_every_program_of_a_game() {
    let (lines, names) = takedowns::game_lines(&[DOS_DAT.to_vec()], "dos", "Rocket Moth, The", "#13", DAY);
    assert_eq!(lines.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["program:0a0b0c0d:4096", "program:ffff0001:512"]);
    assert_eq!(
        names,
        [
            "Rocket Moth, The (1991, Moth Works): MOTH.EXE",
            "Rocket Moth, The (1992, Moth Works): MOTH.COM",
            "Rocket Moth, The (Shareware): Disk1.ima, a disk image: no line",
        ]
    );
    assert!(lines.iter().all(|t| !t.line().contains("Moth"))); // IDs only in the log
    let dir = tmp("doslog");
    let p = log(&dir, &lines.iter().map(|t| t.line() + "\n").collect::<String>());
    let gone = Gone::new(&takedowns::read(&p).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    let aa = rep("aa", 20);
    assert!(gone.dump("dos", &[Some(&aa)], &["11111111:1".into(), "ffff0001:512".into()]));
    assert!(!gone.dump("dos", &[Some(&aa)], &["12345678:9000".into()]));
    assert!(!gone.dump("nes", &[Some(&aa)], &["ffff0001:512".into()]));
}

#[test]
fn test_no_program_suggests() {
    let (lines, near) = takedowns::game_lines(&[DOS_DAT.to_vec()], "dos", "moth", "#13", DAY);
    assert!(lines.is_empty());
    assert_eq!(near, ["Rocket Moth II", "Rocket Moth, The"]);
}

#[test]
fn test_a_program_line_only_for_dos() {
    let dir = tmp("programline");
    for good in [format!("frame\tdos\tprogram:0a0b0c0d:4096\t{DAY}\t#1\twhy"), format!("frame\t\tprogram:0A0B0C0D:4096\t{DAY}\t#1\twhy")] {
        let p = log(&dir, &(good + "\n"));
        assert_eq!(takedowns::read(&p).unwrap().len(), 1);
    }
    for bad in [
        format!("frame\tnes\tprogram:0a0b0c0d:4096\t{DAY}\t#1\twhy"),
        format!("frame\tdos\tprogram:0a0b0c0d\t{DAY}\t#1\twhy"),
        format!("frame\tdos\tprogram:0a0b0c0d:0\t{DAY}\t#1\twhy"),
        format!("frame\tsnes\tprogram:0a0b0c0d:1\t{DAY}\t#1\twhy"),
    ] {
        let p = log(&dir, &(bad.clone() + "\n"));
        assert!(takedowns::read(&p).is_err(), "{bad}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_the_command_reads_dos_dat() {
    let dir = tmp("dosdat");
    let dat = dir.join("DOS.dat");
    std::fs::write(&dat, DOS_DAT).unwrap();
    let (code, out, err) = bin(&[
        "takedown",
        "--game",
        "Rocket Moth, The",
        "--system",
        "dos",
        "--ref",
        "#13",
        "--day",
        DAY,
        "--dat",
        dat.to_str().unwrap(),
        "--why",
        "the holder's notice of 2026-12-14",
    ]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 0);
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            format!("frame\tdos\tprogram:0a0b0c0d:4096\t{DAY}\t#13\tthe holder's notice of 2026-12-14"),
            format!("frame\tdos\tprogram:ffff0001:512\t{DAY}\t#13\tthe holder's notice of 2026-12-14"),
        ]
    );
    assert!(err.contains("2 programs from 3 entries"), "{err}");
}

#[test]
fn test_fetch_takes_dos_dat() {
    let asked = std::cell::RefCell::new(Vec::new());
    takedowns::fetch_dats("dos", |url| {
        asked.borrow_mut().push(url.to_string());
        Ok(DOS_DAT.to_vec())
    })
    .unwrap();
    assert_eq!(asked.into_inner(), [lists::PROGRAM_RAW.replace("{name}", "DOS.dat")]);
}

#[test]
fn test_liner_notes_ids() {
    assert_eq!(systems::liner_notes_id("zx"), "zxspectrum");
    assert_eq!(systems::liner_notes_id("c64"), "c64");
    assert_eq!(systems::from_liner_notes("zxspectrum"), Some("zx"));
    assert_eq!(systems::from_liner_notes("nes"), Some("nes"));
    assert_eq!(systems::from_liner_notes("zx"), None); // not an id Liner Notes knows
    assert_eq!(systems::from_liner_notes("wiiu"), None); // not one Picture Disc captures
}
