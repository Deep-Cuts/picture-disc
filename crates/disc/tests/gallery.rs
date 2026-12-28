//! The view-only review server (`picture-disc review`): the gallery and front page it serves, that
//! it refuses every write, and what it gives out over a connection. Nothing runs a core.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{json, Value};

use disc::review::{Ask, Reply, Site};
use disc::sheet;
use disc::verdicts::{self, Verdict};

const DAY: &str = "2026-12-15";

fn rep(c: &str, n: usize) -> String {
    c.repeat(n)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-gallery-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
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
}

const HOST: &str = "192.168.1.2:8450";

fn ask(site: &Site, method: &str, url: &str) -> Reply {
    site.answer(&Ask { method, url, host: HOST })
}

fn gallery(r: Reply) -> Value {
    assert_eq!(r.status, 200);
    sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap()
}

#[test]
fn the_served_gallery_shows_the_marks_and_takes_none() {
    let s = Sheet::new("served");
    let site = Site::new(&s.work, "nes", &[HOST.into(), "audit.example".into()], false);
    assert_eq!((ask(&site, "GET", "/").status, ask(&site, "GET", "/").what.as_str()), (302, "/nes"));
    let page = || gallery(ask(&site, "GET", "/nes"));
    let first = page();
    let names: Vec<&str> = first["games"].as_array().unwrap().iter().map(|g| g["n"].as_str().unwrap()).collect();
    assert_eq!(names, ["alpha.nes", "zeta.nes"]);
    let zeta = |p: &Value| p["games"][1].clone();
    // Nobody marked it: the rules' picks, unchecked.
    assert_eq!((zeta(&page())["t"].clone(), zeta(&page())["p"].clone()), (json!([rep("1", 16)]), json!([rep("2", 16), rep("3", 16)])));
    assert_eq!(zeta(&page())["st"], "unchecked");

    // An agent's marks show on the next load: a picture out, one brought back, the title still wanted.
    let marks = [
        v("nes", &s.a, "title", &rep("1", 16), "best", "", "more"),
        v("nes", &s.a, "snap", &rep("2", 16), "bad", "", ""),
        v("nes", &s.a, "snap", &rep("3", 16), "best", "", ""),
        v("nes", &s.a, "snap", &rep("6", 16), "ok", "", "@2"),
    ];
    verdicts::write(&s.work.join("verdicts.tsv"), &marks).unwrap();
    let z = zeta(&page());
    assert_eq!(
        (z["p"].clone(), z["st"].clone(), z["nt"].clone(), z["ng"].clone()),
        (json!([rep("3", 16), rep("6", 16)]), json!("pending"), json!(true), json!(false))
    );
    assert_eq!(page()["list"], "all");
    assert_eq!(gallery(ask(&site, "GET", "/nes?list=pending"))["list"], "pending");

    // View only: no write is taken and verdicts.tsv is as the agent left it.
    let before = std::fs::read(s.work.join("verdicts.tsv")).unwrap();
    for method in ["POST", "PUT", "DELETE"] {
        for url in ["/marks", "/nes", "/nes/marks"] {
            assert_eq!(ask(&site, method, url).status, 405, "{method} {url}");
        }
    }
    assert_eq!(ask(&site, "GET", "/nes/marks").status, 404);
    assert_eq!(std::fs::read(s.work.join("verdicts.tsv")).unwrap(), before);
}

#[test]
fn the_gallery_and_front_page_scripts_parse() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: needs node");
        return;
    }
    let s = Sheet::new("gallery-node");
    let file = s.work.join("board.toml");
    std::fs::write(&file, "[[system]]\nname = \"NES\"\nid = \"nes\"\nstage = \"ready\"\n").unwrap();
    let site = Site::new(&s.work, "nes", &[HOST.into()], false).with_board(Some(file));
    for (url, has) in [("/nes", "function openLb("), ("/", "function links("), ("/summary", "function renderDag(")] {
        let page = String::from_utf8(ask(&site, "GET", url).body).unwrap();
        let start = page.find("<script>\n").unwrap() + "<script>\n".len();
        let script = &page[start..start + page[start..].find("</script>").unwrap()];
        let js = s.work.join("page.js");
        std::fs::write(&js, script).unwrap();
        let run = Command::new("node").arg("--check").arg(&js).output().unwrap();
        assert!(run.status.success(), "{url}: {}", String::from_utf8_lossy(&run.stderr));
        assert!(script.contains(has), "{url}");
        // View only: the page never sends anything back.
        assert!(!script.contains("method: \"POST\"") && !script.contains("fetch("), "{url}");
    }
}

#[test]
fn the_front_page_counts_the_lists() {
    let s = Sheet::new("front");
    let file = s.work.join("board.toml");
    let site = Site::new(&s.work, "nes", &[HOST.into()], false).with_board(Some(file.clone()));
    assert_eq!(ask(&site, "GET", "/").status, 500); // no file yet, and it says so
    std::fs::write(
        &file,
        "[[system]]\nname = \"NES\"\nid = \"nes\"\nstage = \"ready\"\n\n[[system]]\nname = \"Amiga\"\nstage = \"later\"\nfiles = 2600\n",
    )
    .unwrap();
    let front = || gallery(ask(&site, "GET", "/"));
    let now = front()["systems"].clone();
    assert_eq!((&now[0]["count"]["games"], &now[0]["count"]["unchecked"], &now[0]["count"]["finished"]), (&json!(2), &json!(2), &json!(0)));
    assert_eq!((&now[1]["name"], &now[1]["files"], &now[1]["count"]), (&json!("Amiga"), &json!(2600), &Value::Null));
    assert_eq!(front()["adult"], 0);
    let none = |kind| v("nes", &s.b, kind, "*", "none", "", "");
    let title = v("nes", &s.a, "title", &rep("1", 16), "best", "", "");
    let snaps = [v("nes", &s.a, "snap", &rep("2", 16), "best", "", ""), v("nes", &s.a, "snap", &rep("3", 16), "ok", "", "@2")];
    verdicts::write(&s.work.join("verdicts.tsv"), &[none("title"), none("snap"), title, snaps[0].clone(), snaps[1].clone()]).unwrap();
    let now = front()["systems"].clone();
    assert_eq!(
        (&now[0]["count"]["finished"], &now[0]["count"]["pending"], &now[0]["count"]["unchecked"]),
        (&json!(1), &json!(1), &json!(0))
    );
    // Counts are kept between loads, but a game captured since counts at once.
    s.report(&rep("12", 20), "gamma.nes", vec![kept("title", 9, 1)], vec![], "nes");
    let now = front()["systems"].clone();
    assert_eq!((&now[0]["count"]["games"], &now[0]["count"]["unchecked"]), (&json!(3), &json!(1)));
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
    let shas = |d: &Value| d["games"].as_array().unwrap().iter().map(|g| g["h"].as_str().unwrap().to_string()).collect::<Vec<_>>();

    let d_only = gallery(ask(&site, "GET", &format!("/nes?only={}", s.a)));
    assert_eq!(shas(&d_only), std::slice::from_ref(&s.a));
    let d_set = gallery(ask(&site, "GET", "/nes?set=sample1&list=finished"));
    assert_eq!(shas(&d_set), std::slice::from_ref(&s.b));
    assert_eq!((d_set["title"].clone(), d_set["list"].clone()), (json!("NES: sample1"), json!("finished")));

    assert_eq!(ask(&site, "GET", "/nes?set=missing").status, 404);
    assert_eq!(ask(&site, "GET", "/nes?set=../foo").status, 404);
    assert_eq!(ask(&site, "GET", "/nes?only=notasha").status, 400);

    let systems = gallery(ask(&site, "GET", "/"))["systems"].clone();
    assert_eq!((&systems[0]["set"], &systems[0]["count"]["games"]), (&json!("sample1"), &json!(1)));
    assert_eq!(&systems[1]["count"]["games"], &json!(2));
    std::fs::write(review_dir.join("sample1.txt"), format!("{}\n{}\n", s.a, s.b)).unwrap(); // the set grew
    let systems = gallery(ask(&site, "GET", "/"))["systems"].clone();
    assert_eq!(&systems[0]["count"]["games"], &json!(2));
}

#[test]
fn the_summary_route_counts_failed_captures_suggestions_and_formulas() {
    let s = Sheet::new("summary");
    let full_sha = rep("11", 20);
    let comp_sha = rep("22", 20);
    let blk_sha = rep("33", 20);
    let sred_sha = rep("44", 20);
    let ssht_sha = rep("55", 20);
    let fail_sha = rep("66", 20);

    let nes_dir = s.work.join("takes/nes");
    std::fs::create_dir_all(nes_dir.join("66")).unwrap();
    // Replace Sheet::new's reports with a clean set covering every pipeline bucket.
    std::fs::remove_dir_all(&nes_dir).unwrap();
    s.report(
        &full_sha,
        "full.nes",
        vec![kept("title", 1, 1), kept("snap", 2, 1), kept("snap", 3, 2), kept("snap", 4, 3), kept("snap", 5, 4)],
        vec![],
        "nes",
    );
    s.report(&comp_sha, "comp.nes", vec![kept("title", 1, 1), kept("snap", 2, 1)], vec![], "nes");
    s.report(&blk_sha, "blk.nes", vec![kept("title", 1, 1), kept("snap", 2, 1)], vec![], "nes");
    s.report(&sred_sha, "sred.nes", vec![kept("title", 1, 1), kept("snap", 2, 1)], vec![], "nes");
    s.report(&ssht_sha, "ssht.nes", vec![kept("title", 1, 1), kept("snap", 2, 1)], vec![], "nes");
    s.report(&s.a, "raw.nes", vec![kept("title", 1, 1), kept("snap", 2, 1)], vec![], "nes");

    let marks = [
        v("nes", &full_sha, "title", &rep("1", 16), "best", "", ""),
        v("nes", &full_sha, "snap", &rep("2", 16), "best", "", ""),
        v("nes", &full_sha, "snap", &rep("3", 16), "ok", "", "@2"),
        v("nes", &full_sha, "snap", &rep("4", 16), "ok", "", "@3"),
        v("nes", &full_sha, "snap", &rep("5", 16), "ok", "", "@4"),
        v("nes", &comp_sha, "title", &rep("1", 16), "best", "", ""),
        v("nes", &comp_sha, "snap", &rep("2", 16), "best", "", "more"),
        v("nes", &blk_sha, "title", &rep("1", 16), "best", "", ""),
        v("nes", &blk_sha, "snap", "*", "none", "", ""),
    ];
    verdicts::write(&s.work.join("verdicts.tsv"), &marks).unwrap();
    std::fs::write(s.work.join("complete.tsv"), format!("{}\nnes\t{comp_sha}\t1\tsingle screen\t{DAY}\n", disc::complete::HEADER)).unwrap();
    std::fs::write(s.work.join("reasons.tsv"), format!("{}\nnes\t{blk_sha}\tbroken\tcrashes on start\t{DAY}\n", disc::reasons::HEADER))
        .unwrap();

    let file = s.work.join("board.toml");
    std::fs::write(&file, "[[system]]\nname = \"NES\"\nid = \"nes\"\nstage = \"working\"\n").unwrap();
    let site = Site::new(&s.work, "nes", &[HOST.into()], false).with_board(Some(file));

    let summary = || gallery(ask(&site, "GET", "/summary"));
    let first = summary();
    assert_eq!(first["tab"], "summary");
    assert_eq!(first["reason_labels"]["broken"], "Broken or truncated dump");
    let c0 = &first["systems"][0]["count"];
    assert_eq!(
        (&c0["games"], &c0["finished"], &c0["full"], &c0["complete"], &c0["blocked"]),
        (&json!(6), &json!(2), &json!(1), &json!(1), &json!(1))
    );
    assert_eq!((&c0["raw"], &c0["suggested"], &c0["failed"], &c0["formulas"]), (&json!(3), &json!(0), &json!(0), &json!(0)));
    assert_eq!(c0["reasons"]["broken"], json!(1));

    // Cache invalidates on suggestions.tsv, formulas/<sys>/<sha1>.json, and failed reports.
    let suggs = [
        v("nes", &sred_sha, "title", &rep("1", 16), "best", "", ""),
        v("nes", &sred_sha, "snap", &rep("2", 16), "best", "", ""),
        v("nes", &ssht_sha, "title", &rep("1", 16), "best", "", ""),
        v("nes", &ssht_sha, "snap", &rep("2", 16), "best", "", "more"),
    ];
    verdicts::write(&s.work.join("suggestions.tsv"), &suggs).unwrap();
    let fdir = s.work.join("formulas/nes");
    std::fs::create_dir_all(&fdir).unwrap();
    std::fs::write(fdir.join(format!("{full_sha}.json")), "{}").unwrap();
    std::fs::write(fdir.join(format!("{sred_sha}.json")), "{}").unwrap();
    let fail_path = s.work.join("takes/nes/66").join(format!("{fail_sha}.json"));
    std::fs::create_dir_all(fail_path.parent().unwrap()).unwrap();
    std::fs::write(&fail_path, json!({"ok": false, "system": "nes", "sha1": fail_sha, "error": "cpu limit"}).to_string()).unwrap();

    let second = summary();
    let c1 = &second["systems"][0]["count"];
    assert_eq!(
        (&c1["suggested"], &c1["suggested_ready"], &c1["suggested_short"], &c1["raw"]),
        (&json!(2), &json!(1), &json!(1), &json!(1))
    );
    assert_eq!((&c1["formulas"], &c1["finished_formula"]), (&json!(2), &json!(1)));
    assert_eq!((&c1["failed"], &c1["failed_by"]["cpu limit"]), (&json!(1), &json!(1)));

    assert_eq!(gallery(ask(&site, "GET", "/nes?list=blocked"))["list"], "blocked");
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
    assert_eq!(ask(&site, "GET", &frame), Reply { status: 200, what: "image/png".into(), body: b"png".to_vec() });
    let (text, up) = (format!("/frames/nes/{}/notes.txt", s.a), format!("/frames/nes/{}/../../x.png", s.a));
    for url in
        [text.as_str(), up.as_str(), "/verdicts.tsv", "/frames/nes/../abc1.png", "/frames/../x/abc1.png", "/nosuch", "/marks", "/all/marks"]
    {
        assert_eq!(ask(&site, "GET", url).status, 404, "{url}");
    }
    let from = |host, method| site.answer(&Ask { method, url: "/nes", host }).status;
    assert_eq!(from("elsewhere.example", "GET"), 403);
    assert_eq!(from("audit.example", "GET"), 200); // its other name
    assert_eq!(from("audit.example", "POST"), 405);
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
        (post, "405"), // its body is read past, and the next request on the connection answered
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
    assert!(!s.work.join("verdicts.tsv").exists());
    to.write_all(format!("GET /nes HTTP/1.0\r\nHost: {at}\r\nConnection: close\r\n\r\n").as_bytes()).unwrap(); // as a proxy asks
    let mut rest = String::new();
    from.read_to_string(&mut rest).unwrap(); // ends, so it closed
    assert!(rest.starts_with("HTTP/1.1 200") && rest.contains("\"games\""), "{rest}");
    drop(idle);
}
