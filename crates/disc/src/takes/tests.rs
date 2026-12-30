use super::*;

const FPS: u32 = 60;

fn sample(frame: u64, sig: Vec<u32>, diff: f64) -> Sample {
    Sample { frame, bg: 0.5, detail: 0.3, colours: 8, diff, sig }
}

#[test]
fn test_counts_only_what_shows() {
    let mut a = vec![0u32; 90];
    a.extend([1; 10]);
    let mut b = vec![0u32; 90];
    b.extend([1; 7]);
    b.extend([2; 3]);
    assert!((differ(&a, &b) - 0.03).abs() < 1e-9);
    assert!((apart(&a, &b) - 0.3).abs() < 1e-9);
    assert_eq!(apart(&[0; 4], &[0; 4]), 0.0);
    assert_eq!(apart(&a, &[1]), 1.0);
}

#[test]
fn apart_ties_to_the_colour_seen_first() {
    // 1 and 2 show as often; 1 first, so it is the sky and only the cells off it count.
    let (a, b) = ([1, 1, 2, 2], [2, 1, 2, 1]);
    assert_eq!(apart(&a, &b), 2.0 / 3.0);
}

#[test]
fn test_logo_is_the_fixed_part_less_the_background() {
    let samples: Vec<Sample> = (6..600)
        .step_by(6)
        .map(|f| {
            let mut sig = vec![3; 10];
            sig.extend([4; 10]);
            sig.extend((0..20).map(|k| (f as u32 / 6 + k) % 5 + 5));
            sig.extend([0; 60]);
            sample(f, sig, 0.05)
        })
        .collect();
    assert_eq!(logo(&samples, 20, FPS, None, None), (0..20).collect::<Vec<_>>());
}

#[test]
fn test_a_frame_round_the_screen_isnt_the_logo() {
    let (w, h) = (16usize, 12usize);
    let frame: BTreeSet<usize> = (0..w * h).filter(|n| [0, h - 1].contains(&(n / w)) || [0, w - 1].contains(&(n % w))).collect();
    let logo_cells: BTreeSet<usize> = [4, 5].iter().flat_map(|r| (5..10).map(move |c| r * w + c)).collect();
    let title = |colour: u32| -> Vec<u32> {
        (0..w * h)
            .map(|n| {
                if frame.contains(&n) {
                    2
                } else if logo_cells.contains(&n) {
                    colour
                } else {
                    0
                }
            })
            .collect()
    };
    let both: Vec<usize> = frame.union(&logo_cells).copied().collect();
    assert_eq!(frame_lines(&both, w, h), frame);
    let held: Vec<Sample> = (6..600).step_by(6).map(|f| sample(f, title(3), 0.05)).collect();
    assert_eq!(logo(&held, 20, FPS, Some(w), None), logo_cells.iter().copied().collect::<Vec<_>>());
    assert_eq!(logo(&held, 20, FPS, None, None), both);
    let cycling: Vec<Sample> = (6..600).step_by(6).map(|f| sample(f, title(3 + (f as u32 / 6) % 4), 0.05)).collect();
    assert_eq!(logo(&cycling, 20, FPS, Some(w), None), Vec::<usize>::new());
    assert_eq!(logo(&cycling, 20, FPS, None, None), frame.iter().copied().collect::<Vec<_>>());
}

#[test]
fn test_rules() {
    let title = sample(60, cells(&[(1, 40), (9, 60)]), 0.0);
    let moving = |frames: std::ops::Range<u64>, head: u32| -> Vec<Sample> {
        let sig = |f: u64| [vec![head; 40], (0..60).map(|k| ((f / 6 + k) % 7) as u32).collect()].concat();
        frames.step_by(6).map(|f| sample(f, sig(f), 0.1)).collect()
    };
    let fade = (1206..1261).step_by(6).map(|f| Sample { bg: 1.0, colours: 1, ..sample(f, vec![0; 100], 0.5) }).collect();
    // Play, a fade, play again, then the title's logo back over moving play.
    let played = [moving(600..1201, 5), fade, moving(1266..1801, 5), moving(1806..2401, 1)].concat();
    let logo: Vec<usize> = (0..40).collect();
    let ranked = |after: &[(String, u64)]| candidates(Some(&title), &logo, &[("played", &played)], FPS, &after.iter().cloned().collect());
    let all = ranked(&[]);
    let frames: BTreeSet<u64> = all.iter().map(|c| c.frame).collect();
    assert!(frames.contains(&600));
    assert!(frames.iter().all(|f| (600..=1140).contains(f) || (1326..=1800).contains(f)), "{frames:?}");
    assert!(all.iter().all(|c| c.moving));
    let later = ranked(&[("played".into(), 1500)]);
    assert!(!later.is_empty() && later.iter().all(|c| c.frame > 1500));
}

#[test]
fn test_a_blink_now_and_then_holds_still() {
    // A dungeon view's health bars blink, 5% of the screen every 1.5 s: steady. A screen
    // changing that much every other sample, or once by a cut, isn't.
    let holds = |diffs: &[f64]| steady(&diffs.iter().enumerate().map(|(k, d)| sample(6 * k as u64, vec![0], *d)).collect::<Vec<_>>());
    let once = |d: f64| [vec![0.0; 6], vec![d], vec![0.0; 9]].concat();
    assert!(holds(&once(0.048)));
    assert!(holds(&[0.0; 16]));
    assert!(!holds(&[0.0, 0.048].repeat(8)));
    assert!(!holds(&once(0.4)));
}

#[test]
fn test_still_title_takes_the_longest_detailed_screen() {
    let at = |f: u64, c: u32, detail: f64, diff: f64| Sample { detail, ..sample(f, vec![c; 10], diff) };
    let mut samples: Vec<Sample> = (6..300).step_by(6).map(|f| at(f, 1, 0.1, 0.0)).collect();
    samples.extend((300..900).step_by(6).map(|f| at(f, 2, 0.4, if f == 300 { 0.2 } else { 0.0 })));
    assert!(samples[still_title(&samples, FPS, 0).unwrap()].frame >= 300);
}

#[test]
fn test_reasons_are_one_fixed_list() {
    assert_eq!(REASONS, ["blank", "fade", "title", "still", "duplicate", "unstable", "boot", "text", "story", "wrong", "other"]);
}

fn cells(parts: &[(u32, usize)]) -> Vec<u32> {
    parts.iter().flat_map(|&(c, n)| std::iter::repeat_n(c, n)).collect()
}

#[test]
fn near_takes_the_samples_either_side() {
    let samples: Vec<Sample> = (6..120).step_by(6).map(|f| sample(f, vec![0], 0.0)).collect();
    let got: Vec<u64> = near(&samples, 5, 12).iter().map(|s| s.frame).collect();
    assert_eq!(got, vec![24, 30, 36, 42, 48]);
    assert_eq!(near(&samples, 0, 12).len(), 3);
}

#[test]
fn a_title_in_other_colours_is_the_title() {
    let title = [0, 0, 1, 2, 2, 0, 3, 0];
    let cycled = [0, 0, 2, 3, 3, 0, 1, 0]; // its letters' colours moved round
    assert!(apart(&cycled, &title) >= APART);
    assert_eq!(title_apart(&cycled, &title), 0.0);
    // Darkening merges background and shadow while keeping distinct foreground colours.
    let bright = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4];
    let darkened = [5, 5, 5, 5, 5, 5, 5, 5, 6, 6, 7, 7];
    assert!(apart(&darkened, &bright) >= APART);
    assert!(apart(&recoloured(&darkened, &bright), &bright) >= APART);
    assert_eq!(title_apart(&darkened, &bright), 0.0);
    // A collapse to fewer than 3 distinct colours is ignored by faded().
    let flat = [9; 12];
    assert_eq!(faded(&bright, &flat), None);
    let play = [1, 1, 0, 0, 2, 2, 3, 3];
    assert!(title_apart(&play, &title) >= APART);
}

#[test]
fn title_apart_only_applies_to_boot_lines() {
    let moving = |sig: Vec<u32>| -> Vec<Sample> { (6..120).step_by(6).map(|f| sample(f, sig.clone(), 0.05)).collect() };
    // On boot, a colour-cycled or darkened copy of the title is still rejected as "title".
    let title_boot = sample(6, cells(&[(0, 40), (1, 20), (2, 20), (3, 20)]), 0.0);
    let cycled = moving(cells(&[(0, 40), (2, 20), (3, 20), (1, 20)]));
    let darkened = moving(cells(&[(5, 60), (6, 20), (7, 20)]));
    for samples in [&cycled, &darkened] {
        let res = judged(Some(&title_boot), &[], &[("boot", samples)], FPS, &BTreeMap::new());
        let at = res.iter().find(|c| c.frame == 60).expect("a candidate");
        assert!(at.reasons.contains(&"title"), "{:?}", at.reasons);
    }
    // On walk, a border changing colour over a distinct playfield stays apart == 1.0.
    let title_walk = sample(6, cells(&[(0, 50), (2, 40), (3, 10)]), 0.0);
    let play_walk = moving(cells(&[(0, 50), (1, 40), (4, 10)]));
    let res = judged(Some(&title_walk), &[], &[("walk", &play_walk)], FPS, &BTreeMap::new());
    let at = res.iter().find(|c| c.frame == 60).expect("a candidate");
    assert_eq!(at.facts["apart"], 1.0);
    assert!(!at.reasons.contains(&"title"), "{:?}", at.reasons);
}

#[test]
fn recoloured_assigns_dense_ids_to_extra_colours() {
    let old = [0, 0, 1, 1];
    let new = [2, 3, 4, 5];
    let mapped = recoloured(&new, &old);
    assert!(mapped.iter().all(|&c| c <= 4), "{mapped:?}");
    let d = title_apart(&new, &old);
    assert!(d.is_finite() && (0.0..=1.0).contains(&d), "{d}");
}

#[test]
fn shifted_logo_catches_scrolling_title() {
    let (w, h) = (16usize, 12usize);
    let mut title = vec![0u32; w * h];
    let mut cells = Vec::new();
    for y in 2..6 {
        for x in 4..12 {
            let c = 1 + ((x + y) % 3) as u32;
            title[y * w + x] = c;
            cells.push(y * w + x);
        }
    }
    let mut scrolled = vec![0u32; w * h];
    for y in 2..6 {
        for x in 4..12 {
            if x >= 6 {
                scrolled[y * w + x - 6] = title[y * w + x];
            }
        }
    }
    assert!(logo_share(&scrolled, &title, &cells).unwrap() < LOGO);
    assert_eq!(shifted_logo_share(&scrolled, &title, &cells, w), Some(1.0));
    let play = vec![4u32; w * h];
    assert_eq!(shifted_logo_share(&play, &title, &cells, w), Some(0.0));
}

#[test]
fn logo_shares() {
    let title = [1, 2, 3, 4];
    assert!(shows_logo(&[1, 2, 3, 0], &title, &[0, 1, 2, 3]));
    assert!(!shows_logo(&[1, 2, 0, 0], &title, &[0, 1, 2, 3]));
    assert_eq!(logo_share(&[1, 2, 0, 0], &title, &[0, 1, 2, 3]), Some(0.5));
    assert_eq!(logo_share(&[1], &title, &[0]), None);
}

// -- judge -------------------------------------------------

fn facts(base: Value, more: Value) -> Facts {
    let mut f = base.as_object().expect("an object").clone();
    f.extend(more.as_object().expect("an object").clone());
    f
}

fn snap(more: Value) -> Vec<&'static str> {
    let base = serde_json::json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": false, "moves": 0.8,
                                 "steady": false, "fallback": false, "apart": 0.6, "logo": 0.1});
    judge(&facts(base, more), "snap", &[])
}

fn title(more: Value) -> Vec<&'static str> {
    judge(&facts(serde_json::json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.0}), more), "title", &[])
}

#[test]
fn each_rule() {
    use serde_json::json;
    assert!(snap(json!({})).is_empty());
    assert!(snap(json!({"answers": true, "repeats": true, "glyphs": 20, "filled": 200})).is_empty());
    assert_eq!(snap(json!({"bg": 0.96, "colours": 2})), ["blank"]);
    assert_eq!(snap(json!({"fade": true})), ["fade"]);
    assert_eq!(snap(json!({"apart": 0.2})), ["title"]);
    assert_eq!(snap(json!({"logo": 0.8})), ["title"]);
    assert_eq!(snap(json!({"moves": 0.3})), ["still"]);
    assert_eq!(snap(json!({"repeats": false})), ["unstable"]);
    assert_eq!(snap(json!({"glyphs": 60, "filled": 80})), ["text"]);
    // A board of tiles reads as glyphs; words are what makes a page, once the pad is answered.
    assert!(snap(json!({"answers": true, "glyphs": 60, "filled": 80, "letters": 10, "lines": 5})).is_empty());
    assert!(snap(json!({"answers": true, "glyphs": 60, "filled": 80, "letters": 40, "lines": 3})).is_empty());
    assert_eq!(snap(json!({"answers": true, "glyphs": 60, "filled": 80, "letters": 40, "lines": 4})), ["text"]);
    assert_eq!(snap(json!({"glyphs": 60, "filled": 80, "letters": 10, "lines": 5})), ["text"]);
    assert_eq!(snap(json!({"answers": false})), ["story"]);
    let sig = "123".repeat(192);
    let f = facts(json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "moves": 0.8, "apart": 0.6}), json!({"screen": sig}));
    assert_eq!(judge(&f, "snap", &[(sig, "READY".into())]), ["boot"]);
    // A sparse screen of many colours passes BLANK_TITLE until BLANK_TITLE_SPARSE.
    let sparse = Sample { frame: 6, bg: 0.98, detail: 0.01, colours: 13, diff: 0.0, sig: vec![0; 4] };
    assert!(!sparse.blank() && !sparse.blank_title());
    let bare = Sample { frame: 6, bg: 0.992, detail: 0.01, colours: 13, diff: 0.0, sig: vec![0; 4] };
    assert!(bare.blank_title());
    assert!(snap(json!({"bg": 0.9975, "colours": SPARSE})).is_empty());
    assert_eq!(snap(json!({"bg": 0.9975, "colours": SPARSE - 1})), ["blank"]);
    assert!(title(json!({"bg": 0.98, "colours": 13})).is_empty());
    assert_eq!(title(json!({"bg": 0.98, "colours": SPARSE_TITLE - 1})), ["blank"]);
    // Play that stops moving after it; the still fallback; a board of words a poke moved.
    assert_eq!(snap(json!({"goes_on": 0.1})), ["still"]);
    assert!(snap(json!({"goes_on": 0.3})).is_empty());
    assert!(snap(json!({"goes_on": 0.0, "steady": true, "fallback": true})).is_empty());
    assert!(snap(json!({"moves": 0.1, "steady": true, "fallback": true})).is_empty());
    assert_eq!(snap(json!({"moves": 0.1, "steady": false, "fallback": true})), ["still"]);
    assert!(snap(json!({"glyphs": 191, "filled": 208, "plays": true})).is_empty());
    assert_eq!(title(json!({"glyphs": 191, "filled": 208, "plays": true, "alone": false})), ["text"]);
    assert!(snap(json!({"glyphs": 11, "filled": 11})).is_empty());
}

#[test]
fn titles() {
    use serde_json::json;
    assert!(title(json!({})).is_empty());
    assert_eq!(title(json!({"bg": 0.992})), ["blank"]);
    assert_eq!(title(json!({"bg": 0.98, "colours": 3})), ["blank"]);
    // A page of text is a title when it is the only one (Libbet's), or when Start left it
    // and it is drawn in tiles (Ninja Gaiden's), else not (Hatris's copyright page).
    assert!(title(json!({"glyphs": 146, "filled": 146, "alone": true})).is_empty());
    assert_eq!(title(json!({"glyphs": 146, "filled": 146, "alone": false})), ["text"]);
    assert_eq!(snap(json!({"glyphs": 153, "filled": 241})), ["text"]);
    assert_eq!(title(json!({"glyphs": 153, "filled": 241, "alone": false})), ["text"]);
    assert!(title(json!({"glyphs": 153, "filled": 241, "alone": false, "start": true})).is_empty());
    assert_eq!(title(json!({"glyphs": 131, "filled": 134, "alone": false, "start": true})), ["text"]);
}

#[test]
fn a_crack_intro_is_a_wrong_title() {
    use serde_json::json;
    assert_eq!(intro_words("BERT PROUDLY PRESENTS\nZONE 7\nGREETINGS TO ALL PIRATES! greetings"), ["PRESENTS", "GREETINGS"]);
    assert!(intro_words("CRACK DOWN\nPRESENTLY").is_empty());
    for (words, bars, wrong) in [
        (json!(["CRACKED"]), 0, true),
        (json!(["TRAINER"]), 0, true),
        (json!(["PRESENTS"]), 8, true),
        (json!(["GREETINGS"]), 5, true),
        (json!(["PRESENTS"]), 2, false),
        (json!(["PRESENTS"]), 0, false),
        (json!(["GREETS"]), 1, false),
        (json!([]), 8, false),
    ] {
        let got = title(json!({"words": words, "bars": bars, "alone": true}));
        assert_eq!(got, if wrong { vec!["wrong"] } else { vec![] }, "{words} {bars}");
    }
    assert!(snap(json!({"words": ["GREETINGS"], "bars": 8})).is_empty());
}

#[test]
fn play_that_stops_moving_after_it() {
    let samples: Vec<Sample> = (6..600)
        .step_by(6)
        .map(|f| Sample {
            frame: f,
            bg: 0.5,
            detail: 0.3,
            colours: 8,
            diff: if f <= 300 { 0.05 } else { 0.0 },
            sig: vec![(f % 7) as u32; 4],
        })
        .collect();
    let got = judged(None, &[], &[("walk", &samples)], 60, &BTreeMap::new());
    let at = |f: u64| got.iter().find(|c| c.frame == f).expect("a candidate").facts.clone();
    assert_eq!(at(240)["goes_on"], 1.0);
    assert_eq!(at(300)["goes_on"], 0.0);
    assert!(!at(594).contains_key("goes_on"));
}

// -- judge over a report's saved facts (verdicts) ---------------------------------------

/// A gameplay take every rule passes.
fn snap_value() -> Value {
    serde_json::json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": false, "moves": 0.8,
           "steady": false, "fallback": false, "apart": 0.6, "logo": 0.1})
}

fn with(base: Value, more: Value) -> Value {
    let mut b = base;
    for (k, v) in more.as_object().unwrap() {
        b[k] = v.clone();
    }
    b
}

#[test]
fn judges_from_the_facts() {
    use serde_json::json;
    let snap = snap_value;
    assert!(judge(&snap(), "snap", &[]).is_empty());
    assert_eq!(judge(&with(snap(), json!({"bg": 0.96, "colours": 2})), "snap", &[]), ["blank"]);
    assert!(judge(&with(snap(), json!({"bg": 0.997, "colours": 9})), "snap", &[]).is_empty());
    assert_eq!(judge(&with(snap(), json!({"fade": true})), "snap", &[]), ["fade"]);
    assert_eq!(judge(&with(snap(), json!({"apart": 0.1})), "snap", &[]), ["title"]);
    assert_eq!(judge(&with(snap(), json!({"logo": 0.8})), "snap", &[]), ["title"]);
    assert_eq!(judge(&with(snap(), json!({"moves": 0.2})), "snap", &[]), ["still"]);
    assert_eq!(judge(&with(snap(), json!({"goes_on": 0.1})), "snap", &[]), ["still"]);
    assert!(judge(&with(snap(), json!({"fallback": true, "steady": true, "moves": 0.0})), "snap", &[]).is_empty());
    assert_eq!(judge(&with(snap(), json!({"repeats": false})), "snap", &[]), ["unstable"]);
    assert!(judge(&with(snap(), json!({"repeats": null})), "snap", &[]).is_empty());
    assert_eq!(judge(&with(snap(), json!({"machine": "READY."})), "snap", &[]), ["boot"]);
    assert_eq!(judge(&with(snap(), json!({"glyphs": 50, "filled": 60})), "snap", &[]), ["text"]);
    assert!(judge(&with(snap(), json!({"glyphs": 50, "filled": 60, "plays": true})), "snap", &[]).is_empty());
    assert_eq!(judge(&with(snap(), json!({"answers": false})), "snap", &[]), ["story"]);
    let title = json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.0});
    assert!(judge(&title, "title", &[]).is_empty());
    assert_eq!(judge(&with(title.clone(), json!({"bg": 0.992})), "title", &[]), ["blank"]);
    assert_eq!(judge(&with(title.clone(), json!({"bg": 0.98, "colours": 3})), "title", &[]), ["blank"]);
    assert_eq!(judge(&with(title.clone(), json!({"glyphs": 50, "filled": 60})), "title", &[]), ["text"]);
    assert!(judge(&with(title.clone(), json!({"glyphs": 50, "filled": 60, "alone": true})), "title", &[]).is_empty());
    assert!(judge(&with(title.clone(), json!({"glyphs": 70, "filled": 100, "start": true})), "title", &[]).is_empty());
    assert_eq!(judge(&with(title.clone(), json!({"words": ["PRESENTS"], "bars": 6})), "title", &[]), ["wrong"]);
}

/// The MSX2's boot logo was offered as a title and as gameplay (2026-12-29): it slides into
/// place, so its frames are far apart from one another, and a game on the same blue isn't it.
#[test]
fn msx_boot_logo_frames_are_boot_screens() {
    use serde_json::json;
    let frames: Vec<&str> = include_str!("msx-boot.txt").lines().collect();
    let [logo, sliding, game] = frames[..] else { panic!("three frames") };
    let built = crate::verdicts::builtin_screens("msx2");
    assert!(known_screen(&json!({"screen": logo}), &built).is_some());
    assert!(known_screen(&json!({"screen": sliding}), &built).is_some());
    assert!(known_screen(&json!({"screen": game}), &built).is_none());
}

/// Trainer menus were offered as Amiga gameplay (2026-12-29), a joystick moving their cursor:
/// two looks that many cracked dumps share, under different words and backdrops.
#[test]
fn amiga_trainer_menus_are_boot_screens() {
    use serde_json::json;
    let frames: Vec<&str> = include_str!("amiga-trainer.txt").lines().collect();
    assert_eq!(frames.len(), 6);
    let built = crate::verdicts::builtin_screens("amiga");
    for [menu, other, game] in frames.as_chunks::<3>().0 {
        assert!(known_screen(&json!({"screen": menu}), &built).is_some());
        assert!(known_screen(&json!({"screen": other}), &built).is_some());
        assert!(known_screen(&json!({"screen": game}), &built).is_none());
    }
}

#[test]
fn known_screens() {
    use crate::pixels::screens_apart;
    use serde_json::json;
    let a = "1".repeat(3 * 192);
    let mut b = a.clone();
    b.replace_range(0..15, &"2".repeat(15)); // five cells
    let screens = vec![(a.clone(), "READY prompt".to_string())];
    assert_eq!(screens_apart(&a, &b), 5);
    assert_eq!(screens_apart(&a, "12"), 192);
    assert_eq!(known_screen(&json!({"screen": a}), &screens), Some("READY prompt"));
    assert_eq!(known_screen(&json!({"screen": b}), &screens), None);
    assert_eq!(known_screen(&json!({"screen": ""}), &screens), None);
    // A looser entry: the CDTV's preferences screen, whose clock moves.
    let loose = vec![(format!("{a}~5"), "clock".to_string())];
    assert_eq!(known_screen(&json!({"screen": b}), &loose), Some("clock"));
    // A built-in line that isn't a whole signature would match nothing and say nothing.
    for system in ["amiga", "cdtv", "neogeocd", "msx2"] {
        let built = crate::verdicts::builtin_screens(system);
        assert!(built.iter().all(|(sig, _)| sig.split('~').next().map(str::len) == Some(3 * 192)), "{system}");
    }
    assert_eq!(judge(&with(snap_value(), json!({"screen": a})), "snap", &screens), ["boot"]);
}

#[test]
fn partial_draw_and_mid_transition_detect_incomplete_frames() {
    let mk = |frame: u64, sig: Vec<u32>, diff: f64| Sample { frame, bg: 0.5, detail: 0.2, colours: 4, diff, sig };
    let mut half = vec![0u32; 100];
    let mut full = vec![0u32; 100];
    half[..20].fill(1);
    full[..20].fill(1);
    full[20..45].fill(2);
    let samples = vec![mk(6, half, 0.2), mk(12, full.clone(), 0.25), mk(18, full.clone(), 0.0), mk(24, full, 0.0)];
    assert!(partial_draw(&samples, 0));
    assert!(mid_transition(&samples, 0));
    assert!(!partial_draw(&samples, 2));
    assert!(!mid_transition(&samples, 2));

    // Scrolling content (drawn cells shift rather than growing in place) is not partial_draw.
    let mut s1 = vec![0u32; 100];
    let mut s2 = vec![0u32; 100];
    s1[..20].fill(1);
    s2[30..70].fill(1);
    let scroll = vec![mk(6, s1, 0.4), mk(12, s2, 0.4)];
    assert!(!partial_draw(&scroll, 0));

    // Cut/wipe boundary with diff > MOVE_HIGH flags both sides of the cut.
    let cut = vec![mk(6, vec![1; 100], 0.0), mk(12, vec![2; 100], 0.8), mk(18, vec![2; 100], 0.0)];
    assert!(mid_transition(&cut, 0));
    assert!(mid_transition(&cut, 1));
    assert!(!mid_transition(&cut, 2));
}

#[test]
fn blank_title_allows_sparse_multicolour_and_noise_is_wrong() {
    use serde_json::json;
    let mk = |bg: f64, colours: usize| Sample { frame: 6, bg, detail: 0.05, colours, diff: 0.0, sig: vec![0; 10] };
    assert!(!mk(0.976, 16).blank_title());
    assert!(!mk(0.978, 4).blank_title());
    assert!(mk(0.976, 3).blank_title());
    assert!(mk(0.992, 16).blank_title());
    let title = json!({"bg": 0.976, "detail": 0.03, "colours": 16, "diff": 0.0});
    assert!(judge(&title, "title", &[]).is_empty());
    assert!(judge(&with(title.clone(), json!({"colours": 4})), "title", &[]).is_empty());
    assert_eq!(judge(&with(title.clone(), json!({"colours": 3})), "title", &[]), ["blank"]);
    assert_eq!(judge(&with(title.clone(), json!({"bg": 0.992})), "title", &[]), ["blank"]);
    assert_eq!(judge(&with(snap_value(), json!({"noise": true})), "snap", &[]), ["wrong"]);
    assert_eq!(judge(&with(title.clone(), json!({"utility": true})), "title", &[]), ["wrong"]);
    assert_eq!(judge(&with(snap_value(), json!({"utility": true})), "snap", &[]), ["wrong"]);
    assert_eq!(judge(&with(title, json!({"title_prompt": true})), "title", &[]), ["wrong"]);
    assert!(judge(&with(snap_value(), json!({"title_prompt": true})), "snap", &[]).is_empty());
}

#[test]
fn vector_rules_spare_sparse_lines_and_reject_solid_blank() {
    use serde_json::json;
    let line_sample = Sample { frame: 60, bg: 0.989, detail: 0.015, colours: 2, diff: 0.001, sig: vec![0; 10] };
    let solid_black = Sample { frame: 66, bg: 1.0, detail: 0.0, colours: 1, diff: 0.0, sig: vec![0; 10] };
    // Non-vector rules still treat sparse 2-colour frames as blank.
    assert!(line_sample.blank());
    assert!(line_sample.blank_title());
    assert!(line_sample.blank_for(false));
    assert!(line_sample.blank_title_for(false));
    // Vector rules spare drawn monochrome lines and reject only empty frames.
    assert!(!line_sample.blank_for(true));
    assert!(!line_sample.blank_title_for(true));
    assert!(solid_black.blank_for(true));
    assert!(solid_black.blank_title_for(true));

    // Monochrome vector gameplay with high glyph share passes blank and text checks, while
    // solid black stays rejected as blank and non-vector frames stay untouched.
    let vec_snap = with(snap_value(), json!({"vector": true, "bg": 0.989, "colours": 2, "glyphs": 340, "filled": 360}));
    assert!(judge(&vec_snap, "snap", &[]).is_empty());
    assert_eq!(judge(&with(vec_snap.clone(), json!({"bg": 1.0, "colours": 1})), "snap", &[]), ["blank"]);
    assert_eq!(judge(&with(vec_snap, json!({"colours": 1})), "snap", &[]), ["blank"]);

    let raster_snap = with(snap_value(), json!({"bg": 0.989, "colours": 2, "glyphs": 340, "filled": 360}));
    assert_eq!(judge(&raster_snap, "snap", &[]), ["blank", "text"]);

    let vec_title = json!({"vector": true, "bg": 0.9946, "detail": 0.0053, "colours": 2, "diff": 0.0, "glyphs": 120, "filled": 130});
    assert!(judge(&vec_title, "title", &[]).is_empty());
    assert_eq!(judge(&with(vec_title, json!({"bg": 1.0, "colours": 1})), "title", &[]), ["blank"]);

    // Vector judged_for does not cascade fade across sparse drawn lines and recognizes fine
    // vector motion (MOVE_LOW_VECTOR <= diff < MOVE_LOW), while flagging true solid black.
    let mut sig_t = vec![0u32; 100];
    sig_t[..4].fill(1);
    let title_s = Sample { frame: 6, bg: 0.994, detail: 0.006, colours: 2, diff: 0.0, sig: sig_t };
    let mut sig_g = vec![0u32; 100];
    sig_g[50..54].fill(1);
    let play: Vec<Sample> = (60..=300)
        .step_by(6)
        .map(|f| Sample { frame: f, bg: 0.986, detail: 0.014, colours: 2, diff: 0.0009, sig: sig_g.clone() })
        .collect();
    let res = judged_for(Some(&title_s), &[], &[("played", &play)], 50, &BTreeMap::new(), None, true);
    let mid = res.iter().find(|c| c.frame == 180).expect("mid candidate");
    assert!(mid.reasons.is_empty(), "{:?}", mid.reasons);
    assert_eq!(mid.facts["fade"], false);
    assert_eq!(mid.facts["vector"], true);

    // Non-vector judged_for keeps the exact raster blank/fade/still rejections.
    let raster_res = judged_for(Some(&title_s), &[], &[("played", &play)], 50, &BTreeMap::new(), None, false);
    let raster_mid = raster_res.iter().find(|c| c.frame == 180).expect("mid candidate");
    assert!(raster_mid.reasons.contains(&"blank"));
    assert!(raster_mid.reasons.contains(&"fade"));
    assert!(!raster_mid.facts.contains_key("vector"));
}

#[test]
fn a_flat_screen_inside_its_border_is_no_title() {
    // 64DD Dezaemon DD: plain grey between black side bars, 94% one colour, ranked over the title.
    let mut sig: Vec<u32> = (0..32 * 24).map(|i| u32::from((2..30).contains(&(i % 32)))).collect();
    assert!(framed_flat(&sig, 32));
    sig[12 * 32 + 16] = 7;
    assert!(!framed_flat(&sig, 32));
    assert_eq!(title(serde_json::json!({"bg": 0.94, "colours": 5, "flat": true})), ["blank"]);
}
