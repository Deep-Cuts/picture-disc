//! Embedded static assets for `picture-disc serve` plus optional self-hosted font serving.

use std::path::Path;

use super::http::Response;

pub const INDEX_HTML: &str = include_str!("web/index.html");
pub const APP_CSS: &str = include_str!("web/app.css");
pub const APP_JS: &str = include_str!("web/app.js");
pub const VIEWS_A_JS: &str = include_str!("web/views_a.js");
pub const VIEWS_B_JS: &str = include_str!("web/views_b.js");
pub const VIEWS_C_JS: &str = include_str!("web/views_c.js");

/// Official Deep Cuts DC-03 Picture Disc mark (exact geometry from deep-cuts-brand).
pub const MARK_PD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">
  <defs><clipPath id="pd-mark-disc"><circle cx="78" cy="52" r="35"/></clipPath></defs>
  <circle cx="78" cy="52" r="37.5" fill="#141210" stroke="#3a342b" stroke-width="2.2"/>
  <g clip-path="url(#pd-mark-disc)">
    <circle cx="78" cy="52" r="35" fill="#141210"/>
    <path d="M 53.25 27.25 A 35 35 0 1 1 85.28 86.24 L 80.91 65.69 A 14 14 0 1 0 68.1 42.1 Z" fill="#b48ead"/>
    <path d="M 56.45 32.6 A 29.0 29.0 0 1 1 82.04 80.72" fill="none" stroke="#141210" stroke-width="2.4"/>
    <path d="M 61.28 36.94 A 22.5 22.5 0 1 1 81.13 74.28" fill="none" stroke="#141210" stroke-width="2.4"/>
    <line x1="78" y1="52" x2="108" y2="22" stroke="#141210" stroke-width="4.5"/>
  </g>
  <circle cx="78" cy="52" r="12" fill="#141210"/>
  <circle cx="78" cy="52" r="5.5" fill="#b48ead"/>
  <rect x="11" y="42" width="84" height="66" rx="10" fill="#141210"/>
  <rect x="14.5" y="45.5" width="77" height="59" rx="7" fill="#f2e8d5"/>
  <rect x="21.5" y="52.5" width="63" height="45" rx="4" fill="#141210"/>
  <polygon points="26,91.5 26,77 40,77 48,69 62,69 62,61 79,61 79,91.5" fill="#b48ead"/>
  <path d="M 27 62 V 57 H 34 M 73 57 H 79 V 62" fill="none" stroke="#f2e8d5" stroke-width="2.4" stroke-linecap="square"/>
  <circle cx="38" cy="64" r="3.4" fill="#f2e8d5"/>
</svg>"##;

/// Official Deep Cuts DC-01 Liner Notes mark (for sibling bridge badge only).
pub const MARK_LN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">
  <defs><clipPath id="ln-mark-disc"><circle cx="82" cy="64" r="34"/></clipPath></defs>
  <circle cx="82" cy="64" r="36.5" fill="#141210" stroke="#3a342b" stroke-width="2.2"/>
  <g clip-path="url(#ln-mark-disc)">
    <circle cx="82" cy="64" r="34" fill="#141210"/>
    <path d="M 86.73 30.33 A 34 34 0 1 1 70.37 95.95 L 77.21 77.16 A 14 14 0 1 0 83.95 50.14 Z" fill="#f2a65a"/>
    <path d="M 84.48 35.61 A 28.5 28.5 0 1 1 71.32 90.42" fill="none" stroke="#141210" stroke-width="2.4"/>
    <path d="M 83.92 42.08 A 22 22 0 1 1 73.76 84.4" fill="none" stroke="#141210" stroke-width="2.4"/>
    <line x1="82" y1="64" x2="112" y2="34" stroke="#141210" stroke-width="4.5"/>
  </g>
  <circle cx="82" cy="64" r="12" fill="#141210"/>
  <circle cx="82" cy="64" r="5.5" fill="#f2a65a"/>
  <rect x="12" y="20" width="66" height="88" rx="9" fill="#141210"/>
  <rect x="15.5" y="23.5" width="59" height="81" rx="6.5" fill="#f2e8d5"/>
  <polygon points="15.5,23.5 46,23.5 15.5,54" fill="#f2a65a"/>
  <line x1="15.5" y1="54" x2="46" y2="23.5" stroke="#141210" stroke-width="3.5"/>
  <polygon points="25,62 64,62 60,67 25,67" fill="#141210"/>
  <polygon points="25,73 57,73 53,78 25,78" fill="#141210"/>
  <polygon points="25,84 63,84 59,89 25,89" fill="#141210"/>
</svg>"##;

pub fn serve_asset(name: &str) -> Option<Response> {
    let (ctype, body, cache) = match name {
        "app.css" => ("text/css; charset=utf-8", APP_CSS.as_bytes(), "no-store"),
        "app.js" => ("application/javascript; charset=utf-8", APP_JS.as_bytes(), "no-store"),
        "views_a.js" => ("application/javascript; charset=utf-8", VIEWS_A_JS.as_bytes(), "no-store"),
        "views_b.js" => ("application/javascript; charset=utf-8", VIEWS_B_JS.as_bytes(), "no-store"),
        "views_c.js" => ("application/javascript; charset=utf-8", VIEWS_C_JS.as_bytes(), "no-store"),
        "mark.svg" => ("image/svg+xml", MARK_PD_SVG.as_bytes(), "public, max-age=86400"),
        "liner-mark.svg" => ("image/svg+xml", MARK_LN_SVG.as_bytes(), "public, max-age=86400"),
        _ => return None,
    };
    Some(Response::text(200, ctype, body, cache))
}

const ALLOWED_FONTS: [&str; 7] = [
    "source-serif-4-latin-opsz-normal.woff2",
    "source-serif-4-latin-opsz-italic.woff2",
    "ibm-plex-sans-latin-400-normal.woff2",
    "ibm-plex-sans-latin-400-italic.woff2",
    "ibm-plex-sans-latin-500-normal.woff2",
    "ibm-plex-sans-latin-600-normal.woff2",
    "ibm-plex-mono-latin-400-normal.woff2",
];

pub fn serve_font(fonts_dir: Option<&Path>, name: &str) -> Response {
    if !ALLOWED_FONTS.contains(&name) {
        return Response::err(404, "No such font.");
    }
    let Some(dir) = fonts_dir else {
        return Response::err(404, "Self-hosted fonts not configured.");
    };
    match std::fs::read(dir.join(name)) {
        Ok(bytes) => Response::text(200, "font/woff2", bytes, "public, max-age=31536000, immutable"),
        Err(_) => Response::err(404, "Font file missing."),
    }
}
