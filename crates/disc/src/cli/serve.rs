//! `picture-disc serve` (the full Picture Disc Studio server) and `picture-disc review`
//! (the view-only review gallery alias).

use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Args;

use super::{expand, system_names, work_folder};
use crate::serve::config::Overrides;

#[derive(Args)]
pub struct ReviewArgs {
    /// the system / opens on without --board; the others are at /<system>
    #[arg(long, value_parser = system_names())]
    pub system: String,
    /// the address to serve on: this machine's own on your network, or nothing but this machine can reach it
    #[arg(long, value_name = "IP:PORT", default_value = "127.0.0.1:8450")]
    pub listen: SocketAddr,
    /// a name it is also opened by, such as a proxy's (repeatable)
    #[arg(long, value_name = "HOST")]
    pub host: Vec<String>,
    /// one card a game, its best copy's, by the games lists in <work>/games
    #[arg(long)]
    pub by_game: bool,
    /// the front page at /: each system's stage, from this TOML file (docs/review.md)
    #[arg(long, value_name = "FILE")]
    pub board: Option<PathBuf>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    pub work: Option<PathBuf>,
}

#[derive(Args)]
pub struct ServeArgs {
    /// address to bind (or PICTURE_DISC_LISTEN, default 127.0.0.1:8450)
    #[arg(long, value_name = "IP:PORT")]
    pub listen: Option<SocketAddr>,
    /// additional allowed Host header value, such as a reverse proxy hostname (repeatable)
    #[arg(long, value_name = "HOST")]
    pub host: Vec<String>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long, value_name = "DIR")]
    pub work: Option<PathBuf>,
    /// folder of <core>_libretro.so files (or PICTURE_DISC_CORES)
    #[arg(long, value_name = "DIR")]
    pub cores: Option<PathBuf>,
    /// ROM library folder, read-only (or PICTURE_DISC_ROMS)
    #[arg(long, value_name = "DIR")]
    pub roms: Option<PathBuf>,
    /// BIOS / system files folder (or PICTURE_DISC_BIOS)
    #[arg(long, value_name = "DIR")]
    pub bios: Option<PathBuf>,
    /// optional board.toml describing system stages and review sets (or PICTURE_DISC_BOARD)
    #[arg(long, value_name = "FILE")]
    pub board: Option<PathBuf>,
    /// optional sibling Liner Notes base URL (or PICTURE_DISC_LINER_NOTES)
    #[arg(long, value_name = "URL")]
    pub liner_notes: Option<String>,
    /// optional Liner Notes frames/ folder for --own sync (or PICTURE_DISC_FRAMES_OUT)
    #[arg(long, value_name = "DIR")]
    pub frames_out: Option<PathBuf>,
    /// optional Deep-Cuts/masters checkout for maintainer publishing (or PICTURE_DISC_MASTERS)
    #[arg(long, value_name = "DIR")]
    pub masters: Option<PathBuf>,
    /// optional folder of self-hosted woff2 fonts (or PICTURE_DISC_FONTS)
    #[arg(long, value_name = "DIR")]
    pub fonts: Option<PathBuf>,
    /// show every captured dump separately instead of grouping one card per game
    #[arg(long)]
    pub all_dumps: bool,
    /// allow writable access when bound to a non-loopback address or extra --host (or PICTURE_DISC_OPEN=1)
    #[arg(long)]
    pub open: bool,
    /// refuse all non-GET/HEAD requests with 405 and disable write UI
    #[arg(long)]
    pub read_only: bool,
}

fn env_opt(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn env_path(arg: Option<&PathBuf>, name: &str) -> Option<PathBuf> {
    arg.map(|p| expand(p)).or_else(|| env_opt(name).map(|s| expand(&PathBuf::from(s))))
}

pub fn cmd_review(a: ReviewArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let listener = match std::net::TcpListener::bind(a.listen) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("review: {}: {e}", a.listen);
            return 1;
        }
    };
    println!("review: http://{}/ (view only, from {})", a.listen, work.display());
    let hosts = [&[a.listen.to_string()], a.host.as_slice()].concat();
    crate::review::serve(crate::review::Site::new(&work, &a.system, &hosts, a.by_game).with_board(a.board), &listener);
    1
}

pub fn cmd_serve(a: ServeArgs) -> i32 {
    let mut extra_hosts = Vec::new();
    if let Some(env_hosts) = env_opt("PICTURE_DISC_HOSTS") {
        for h in env_hosts.split(',').map(str::trim).filter(|h| !h.is_empty()) {
            extra_hosts.push(h.to_string());
        }
    }
    for h in a.host {
        let t = h.trim();
        if !t.is_empty() {
            extra_hosts.push(t.to_string());
        }
    }
    let listen = match a.listen {
        Some(addr) => addr,
        None => match env_opt("PICTURE_DISC_LISTEN") {
            Some(raw) => match raw.parse::<SocketAddr>() {
                Ok(addr) => addr,
                Err(e) => {
                    eprintln!("serve: PICTURE_DISC_LISTEN={raw}: {e}");
                    return 1;
                }
            },
            None => "127.0.0.1:8450".parse().expect("valid default listen addr"),
        },
    };
    let work = work_folder(a.work.as_deref());
    if !a.read_only {
        let open = a.open || env_opt("PICTURE_DISC_OPEN").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        if !open && (!listen.ip().is_loopback() || !extra_hosts.is_empty()) {
            eprintln!(
                "serve: refusing writable server on {listen} (no built-in login). Use --read-only, bind 127.0.0.1 without --host, or pass --open (PICTURE_DISC_OPEN=1) on a trusted network."
            );
            return 1;
        }
        if let Err(e) = std::fs::create_dir_all(&work) {
            eprintln!("serve: {}: {e}", work.display());
            return 1;
        }
    }
    let listener = match std::net::TcpListener::bind(listen) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("serve: {listen}: {e}");
            return 1;
        }
    };
    let mut hosts = vec![listen.to_string()];
    if listen.ip().is_loopback() {
        let port = listen.port();
        hosts.push(format!("localhost:{port}"));
        hosts.push(format!("127.0.0.1:{port}"));
        hosts.push(format!("[::1]:{port}"));
    }
    hosts.extend(extra_hosts.iter().cloned());
    let overrides = Overrides {
        roms_dir: env_path(a.roms.as_ref(), "PICTURE_DISC_ROMS"),
        cores_dir: env_path(a.cores.as_ref(), "PICTURE_DISC_CORES"),
        bios_dir: env_path(a.bios.as_ref(), "PICTURE_DISC_BIOS"),
        board_file: env_path(a.board.as_ref(), "PICTURE_DISC_BOARD"),
        liner_notes_url: a
            .liner_notes
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| env_opt("PICTURE_DISC_LINER_NOTES")),
        frames_out_dir: env_path(a.frames_out.as_ref(), "PICTURE_DISC_FRAMES_OUT"),
        masters_dir: env_path(a.masters.as_ref(), "PICTURE_DISC_MASTERS"),
        fonts_dir: env_path(a.fonts.as_ref(), "PICTURE_DISC_FONTS"),
    };
    let studio = match crate::serve::Studio::new(work.clone(), hosts, !a.all_dumps, a.read_only, overrides) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("serve: {e}");
            return 1;
        }
    };
    let mode = if a.read_only { "read-only" } else { "studio" };
    println!("serve: http://{listen}/ ({mode}, work {})", work.display());
    crate::serve::run(studio, &listener);
    0
}
