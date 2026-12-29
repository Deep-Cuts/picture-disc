# Picture Disc Studio (`picture-disc serve`)

Picture Disc Studio is an optional self-hosted web server that wraps every
Picture Disc CLI workflow in one dark-mode control room (Deep Cuts `DC-03`,
muted plum `#b48ead`). Run it on its own, or alongside
[Liner Notes](https://github.com/Deep-Cuts/liner-notes) (`DC-01`) when you want
to capture, review, and drop screenshots for your own shelf straight into your
local Liner Notes instance.

For the static offline contact sheet and the view-only gallery alias
(`picture-disc review`), see [docs/review.md](review.md).

## Start the server

```sh
./picture-disc serve \
  --work /path/to/work \
  --cores /path/to/cores \
  --roms /path/to/roms \
  --listen 127.0.0.1:8450
```

Add `--host disc.example` (repeatable) or set `PICTURE_DISC_HOSTS` when serving
behind a reverse proxy. Loopback binds (`127.0.0.1` / `localhost` / `[::1]`)
automatically accept those three loopback names on the bound port.

All flags also have environment variables:

| Flag | Env | Purpose |
| --- | --- | --- |
| `--listen IP:PORT` | `PICTURE_DISC_LISTEN` | Bind address (default `127.0.0.1:8450`). |
| `--host HOST` | `PICTURE_DISC_HOSTS` | Allowed `Host` header values (comma-separated in env). |
| `--work DIR` | `PICTURE_DISC_WORK` | Work folder (`takes/`, `frames/`, `verdicts.tsv`, `studio.toml`). |
| `--cores DIR` | `PICTURE_DISC_CORES` | Folder holding built `<core>_libretro.so` files. |
| `--roms DIR` | `PICTURE_DISC_ROMS` | Read-only ROM library folder. |
| `--bios DIR` | `PICTURE_DISC_BIOS` | Optional BIOS/system files folder for BIOS checklist. |
| `--board FILE` | `PICTURE_DISC_BOARD` | Optional `board.toml` for system stages and named review sets. |
| `--liner-notes URL` | `PICTURE_DISC_LINER_NOTES` | Optional Liner Notes base URL (`http://` or `https://`). |
| `--frames-out DIR` | `PICTURE_DISC_FRAMES_OUT` | Writable Liner Notes `frames/` folder for `publish --own`. |
| `--masters DIR` | `PICTURE_DISC_MASTERS` | Optional `Deep-Cuts/masters` checkout for maintainer gates. |
| `--fonts DIR` | `PICTURE_DISC_FONTS` | Optional folder of self-hosted woff2 fonts (allowlisted names). |
| `--all-dumps` | | Show every captured dump separately instead of `--by-game`. |
| `--open` | `PICTURE_DISC_OPEN=1` | Allow writable mode on non-loopback binds or with extra `--host` values. |
| `--read-only` | | Refuse every non-GET/HEAD request with HTTP `405` and hide write controls. |

Flags and environment variables override `<work>/studio.toml` and appear locked
in the setup wizard. Core builds also honor `PICTURE_DISC_PATCHES` (defaults to
`/opt/picture-disc/cores/patches` if present, then the repo's `cores/patches`)
and `PICTURE_DISC_TESTS` (when absent or missing `roms/`, builds pass
`--untuned`).

## Views

- **Overview (`#/`)**: Per-system progress bars, KPIs, review sets from
  `board.toml` and `<work>/review/*.txt`, and an optional Liner Notes missing
  games callout when `liner_notes_url` is reachable.
- **Summary & Flow (`#/summary`)**: Stage funnel (`Not started`, `Capturing`,
  `Suggested`, `In review`, `Settled`), interactive SVG pipeline diagram, and
  sortable per-system table.
- **Welcome Wizard (`#/welcome`)**: Four-step setup writing `<work>/studio.toml`:
  ROM folder, optional Liner Notes link, cores/BIOS paths (with explicit
  non-commercial opt-in toggle), and worker/pace defaults.
- **Capture & Library (`#/capture`)**:
  - *Workers & Queue*: Launch `batch`, `search`, `search --apply`, and
    `dev more` jobs with live Server-Sent Events logs, `Pause` (`SIGSTOP`),
    `Resume` (`SIGCONT`), and `Cancel` (`SIGTERM` then `SIGKILL`). Pausing a
    batch stops scheduling new dumps while in-flight workers finish their
    current dump.
  - *Library Scanner*: Fast in-process filter over `<work>/hashes.jsonl` with
    one-click single-dump capture or Hand Play.
  - *Cost & Telemetry*: Aggregate CPU time, success rate, peak RSS, and per-system
    bars from `<work>/runs.tsv`.
- **Review Workbench (`#/review/<system>`)**: Unified queue across `Unchecked`,
  `New picks`, `Pending`, `With a reason`, `Finished`, `Adult`, and `All`, plus
  a toggleable contact-sheet grid view, drag-and-drop Title/Gameplay buckets,
  take promotion/demotion, full take facts inspector, `adult`/`rotate`/`complete`/
  `reason` flags, `boot` screen teaching into `screens/<system>.tsv`, zero-image
  `--share` export modal, and live `verdicts replay` bar.
  - Shortcuts: `Left`/`Right` prev/next game, `G` grid toggle, `Enter` save &
    next, `B` none fit, `N` needs play, `T` needs title, `R` block reason,
    `A` toggle adult, `C` toggle complete `<4`, `W` rotate 90 degrees, `F` open
    lightbox, `U` undo draft change.
- **Hand-Play Studio (`#/play`)**: Spawns `picture-disc dev play` headless
  sessions (up to 4 concurrent, 15-minute idle reaper), proxies Unix socket
  commands, shows checkpoint filmstrips with `back:FRAME` rewind, pins
  `title`/`snaps`, verifies from power-on, and saves validated JSON scripts to
  `<work>/scripts/<system>/<sha1>.json`.
- **Formulas & Verify (`#/formulas`)**: Browse zero-image formulas, trigger
  `formulas export` and `formulas replay`, and verify contributor submissions
  via `picture-disc verify`.
- **Cores, BIOS & Lists (`#/cores`)**: View pinned commits and patch counts,
  check BIOS filenames for 15 systems, build or adopt cores (with explicit
  non-commercial opt-in), update `libretro-database` DATs, import TOSEC packs,
  and rebuild MAME arcade sets.
- **Publish & Liner Notes Bridge (`#/publish`)**: Live diff against
  `index.tsv`, `publish --own` (writes `NOT-FOR-UPLOAD`), maintainer `masters`
  fair-use/takedown checks, `takedown` preview lines from DATs, and shard
  `merge`.

## Sibling setup with Liner Notes

Run both services side by side via [docker/compose.yml](../docker/compose.yml)
and [docker/server.Dockerfile](../docker/server.Dockerfile), sharing `/roms`
read-only and `/frames` (writable by Picture Disc, read-only for Liner Notes).
Liner Notes serves missing counts from `GET /api/missing`; if a Liner Notes
deployment does not expose `GET /api/captures` over HTTP, export
`games/<system>.tsv` via `python -m linernotes captures <system>`.

## Security model

- **No built-in login.** Studio refuses to start in writable mode on a
  non-loopback bind or with extra `--host` / `PICTURE_DISC_HOSTS` entries unless
  `--open` (`PICTURE_DISC_OPEN=1`) is explicitly set. Use `--read-only` or an
  authenticating reverse proxy on any shared network.
- Every request must match an allowed `Host` header (default `:80`/`:443`
  normalized); mismatches return `403`.
- In `--read-only` mode, every non-`GET`/`HEAD` request returns `405`.
- Every mutating request requires `X-Picture-Disc: 1`, rejects cross-origin
  `Origin` headers, and rejects cross-site `Sec-Fetch-Site` headers (`403`).
- Responses include `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, and a strict
  `Content-Security-Policy` (`frame-ancestors 'none'; script-src 'self'`), with
  no wildcard CORS.
- HTTP parser enforces a 32 KB header cap, 4 MiB body cap, rejects duplicate
  `Content-Length`/`Host` headers, non-token header names, non-digit lengths,
  and `Transfer-Encoding` (`411`).
- Paths for single-dump captures are canonicalized inside `roms_dir` to block
  `..` and symlink escapes; frames only serve `[a-zA-Z0-9]+.png` under valid
  `<system>/<40-hex sha1>/`; fonts are restricted to a fixed filename allowlist.
- Publish `--own` only writes to the configured `frames_out_dir`.
- Non-commercial pinned cores require explicit opt-in in config or per-request
  acknowledgement.
- No ROMs, BIOS files, or cores are ever served or bundled.

## HTTP API summary

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/api/health` | Liveness, `read_only`, version. |
| `GET`/`POST` | `/api/config` | Read effective config or persist `studio.toml`. |
| `GET` | `/api/events` | SSE stream (`job_update`, `job_log`, 15 s keepalive). |
| `GET` | `/api/overview`, `/api/summary` | System totals, stages, review sets, replay summary. |
| `GET` | `/api/search?q=` | Search systems, games, and SHA-1s. |
| `GET` | `/api/review/:target` | Paginated review queue (`<sys>`, `all`, or `adult`). |
| `GET` | `/api/review/:system/:sha1` | Full report, script, and formula detail. |
| `POST` | `/api/verdicts`, `/api/flags`, `/api/screens/teach` | Atomic TSV curation writes. |
| `GET`/`POST` | `/api/verdicts/replay` | Replay rules against `verdicts.tsv`. |
| `GET`/`POST` | `/api/scan`, `GET /api/cost` | Scan cache view, trigger rescan, CPU cost stats. |
| `GET` | `/api/jobs` | List active and recent jobs. |
| `POST` | `/api/jobs/{batch,capture,search,search/apply,more}` | Spawn background CLI jobs. |
| `POST` | `/api/jobs/:id/{pause,resume,cancel}` | Signal job process group. |
| `GET` | `/api/cores`, `POST /api/cores/{build,adopt}` | Core pins, BIOS checklist, build/adopt. |
| `GET` | `/api/lists`, `POST /api/lists/{update,tosec}` | Dump lists and TOSEC pack import. |
| `POST` | `/api/arcade/sets` | Rebuild MAME arcade sets. |
| `GET` | `/api/sibling`, `POST /api/sibling/pull` | Liner Notes probe and `games/*.tsv` pull. |
| `GET` | `/api/publish/diff`, `POST /api/publish/{own,repo}` | Sync diff and publishing jobs. |
| `POST` | `/api/takedown/{check,preview}`, `POST /api/merge` | Takedown checks/previews and shard merge. |
| `GET` | `/api/formulas`, `GET /api/formulas/:sys/:sha1` | Browse capture formulas. |
| `POST` | `/api/formulas/{export,replay}`, `POST /api/verify` | Export/replay formulas and verify submissions. |
| `POST` | `/api/share/:system/:sha1` | Build zero-image `--share` submission JSON. |
| `GET` | `/api/play`, `POST /api/play/start` | List or spawn headless Hand-Play sessions. |
| `POST` | `/api/play/:id/{cmd,verify,save,close}` | Proxy socket command, verify, save script, close. |
| `GET` | `/api/play/:id/shot/:name` | Serve session PNG shot (`NNNNNN.png`). |
