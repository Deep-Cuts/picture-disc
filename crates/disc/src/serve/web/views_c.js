/* Views: Hand-Play Studio (#/play), Formulas (#/formulas), Cores & Lists (#/cores), Publish (#/publish). */
"use strict";

PD.viewers.play = async function (main, initSys, initSha) {
  const seq = PD.routeSeq;
  let alive = true;
  const active = () => alive && PD.routeSeq === seq;

  let session = null;
  let booting = false;
  let curSys = initSys;
  let curSha = initSha;
  let script = { inputs: [], snaps: [], beside: true };
  let shots = [];
  let frame = 0;
  let plug = "pad";
  let stripScrollLeft = 0;
  let prevShotCount = 0;
  let curPlayFit = null;
  let playResizeRaf = 0;
  const schedulePlayFit = () => {
    if (!curPlayFit || playResizeRaf) return;
    playResizeRaf = requestAnimationFrame(() => {
      playResizeRaf = 0;
      if (active() && curPlayFit) curPlayFit();
    });
  };
  const onPlayResize = () => schedulePlayFit();
  const playResizeObs = typeof ResizeObserver !== "undefined" ? new ResizeObserver(schedulePlayFit) : null;
  if (playResizeObs) playResizeObs.observe(main);
  window.addEventListener("resize", onPlayResize);

  async function sendCmd(cmd) {
    if (!session) return;
    const prevFrame = frame;
    try {
      const r = await api(`/api/play/${session.id}/cmd`, { method: "POST", json: { cmd } });
      if (r.error) toast(r.error, true);
      if (!active()) return;
      if (r.frame != null) frame = Number(r.frame);
      if (r.inputs) script.inputs = r.inputs;
      if (cmd.split(";").some((p) => p.trim().startsWith("back:")) || frame < prevFrame) {
        shots = shots.filter((s) => s.frame <= frame);
      }
      if (r.pictures) {
        for (const [f, url] of Object.entries(r.pictures)) {
          const fn = Number(f);
          const existing = shots.find((s) => s.frame === fn);
          if (existing) existing.url = url;
          else shots.push({ frame: fn, url });
        }
      }
      if (r.shots) {
        r.shots.forEach((s) => {
          const fr = Array.isArray(s) ? s[0] : s.frame;
          const url = Array.isArray(s) ? s[1] : s.url;
          if (!url) return;
          const existing = shots.find((x) => x.frame === fr);
          if (existing) existing.url = url;
          else shots.push({ frame: fr, url });
        });
      }
      shots.sort((a, b) => a.frame - b.frame);
      render();
    } catch (e) { toast(e.message, true); }
  }

  function render() {
    if (!active()) return;
    if (!session) {
      curPlayFit = null;
      stripScrollLeft = 0;
      prevShotCount = 0;
      const sysIn = h("select", { onchange: (e) => { curSys = e.target.value; } }, ...PD.systems.map((s) => h("option", { value: s.id, selected: s.id === curSys }, `${s.name} (${s.id})`)));
      const shaIn = h("input", { class: "text mono", value: curSha, placeholder: "40-hex dump SHA-1", oninput: (e) => { curSha = e.target.value; } });
      mount(main,
        h("div", { class: "page-head" }, h("div", null, h("h1", null, "Hand-Play Studio"), h("p", null, "Drive any captured game headless in the browser and save deterministic scripts."))),
        h("div", { class: "card", style: "max-width:560px" },
          h("div", { class: "wf-fields" },
            h("label", { class: "field" }, "System", sysIn),
            h("label", { class: "field" }, "Dump SHA-1", shaIn),
            h("button", {
              type: "button", class: "btn primary", disabled: PD.readOnly || booting, onclick: async () => {
                if (booting) return;
                booting = true;
                render();
                try {
                  const res = await api("/api/play/start", { method: "POST", json: { system: sysIn.value, sha1: shaIn.value.trim() } });
                  if (!active()) {
                    api(`/api/play/${res.id}/close`, { method: "POST" }).catch(() => {});
                    return;
                  }
                  session = res;
                  if (res.script) script = res.script;
                  if (res.script && res.script.plug) plug = res.script.plug;
                  shots = [];
                  frame = (res.state && res.state.frame) || 0;
                  if (res.state && res.state.pictures) {
                    Object.entries(res.state.pictures).forEach(([f, u]) => shots.push({ frame: Number(f), url: u }));
                  }
                  if (res.state && res.state.shots) {
                    res.state.shots.forEach((s) => {
                      const fr = Array.isArray(s) ? s[0] : s.frame;
                      const url = Array.isArray(s) ? s[1] : s.url;
                      if (url && !shots.some((x) => x.frame === fr)) shots.push({ frame: fr, url });
                    });
                    shots.sort((a, b) => a.frame - b.frame);
                  }
                  render();
                } catch (e) {
                  toast(e.message, true);
                } finally {
                  booting = false;
                  if (active() && !session) render();
                }
              }
            }, booting ? "Booting..." : "Boot Game Session"),
          ),
        ),
      );
      return;
    }

    const prevStrip = main.querySelector(".strip");
    if (prevStrip) stripScrollLeft = prevStrip.scrollLeft;

    const curShot = shots.find((s) => s.frame === frame) || [...shots].reverse().find((s) => s.frame <= frame) || (shots.length ? shots[shots.length - 1] : null);
    const cmdIn = h("input", { class: "text mono", placeholder: "cmd (e.g. type:START or g:120,80)" });
    const vpImg = curShot ? h("img", {
      src: curShot.url, class: "px", alt: "live frame", onload: schedulePlayFit, onclick: (e) => {
        const rect = e.target.getBoundingClientRect();
        const nx = (e.clientX - rect.left) / rect.width;
        const ny = (e.clientY - rect.top) / rect.height;
        if (plug === "zapper") {
          const x = Math.round(nx * (e.target.naturalWidth || 256));
          const y = Math.round(ny * (e.target.naturalHeight || 240));
          sendCmd(`g:${x},${y}`);
        } else {
          const x = Math.round(nx * 256);
          const y = Math.round(ny * 192);
          sendCmd(`c:${x},${y}`);
        }
      }
    }) : h("div", { class: "empty" }, "Click Shot or +60f");
    const vpBox = h("div", { class: "vp-box" }, vpImg);
    const stripEl = h("div", { class: "strip" }, ...shots.map((s) => h("div", { class: "kf", onclick: () => sendCmd(`back:${s.frame};shot`) },
      h("img", { src: s.url, class: "px", alt: `f:${s.frame}` }),
      h("div", null, h("span", null, `back:${s.frame}`), h("b", { style: "color:var(--plum)" }, (script.snaps || []).includes(s.frame) ? "S" : script.title === s.frame ? "T" : "")),
    )));
    PD.enableHorizWheel(stripEl);

    mount(main,
      h("div", { class: "page-head", style: "margin-bottom:8px" },
        h("div", null, h("h1", null, `Hand Play: ${session.system}`), h("p", { class: "mono" }, `sha1 ${shortSha(session.sha1)} | frame ${frame}`)),
        h("div", { class: "row" },
          h("button", {
            type: "button", class: "btn small", onclick: async () => {
              try {
                const v = await api(`/api/play/${session.id}/verify`, { method: "POST", json: { script } });
                if (active()) toast(`Power-on verify: ${v.kept} kept, ${v.unstable} unstable.`);
              } catch (e) { toast(e.message, true); }
            }
          }, "Verify Power-On"),
          h("button", {
            type: "button", class: "btn primary small", onclick: async () => {
              try {
                const res = await api(`/api/play/${session.id}/save`, { method: "POST", json: { system: session.system, sha1: session.sha1, script, recapture: true } });
                if (res && res.job) toast(`Script saved and recapture ${res.job.state}.`);
                else toast(`Script saved, but recapture did not start${res && res.job_error ? ": " + res.job_error : "."}`, true);
              } catch (e) { toast(e.message, true); }
            }
          }, "Save & Recapture"),
          h("button", { type: "button", class: "btn small danger", onclick: async () => { await api(`/api/play/${session.id}/close`, { method: "POST" }).catch(() => {}); session = null; render(); } }, "Close"),
        ),
      ),
      h("div", { class: "play-grid" },
        h("div", { class: "card", style: "display:flex;flex-direction:column;gap:8px;padding:10px" },
          vpBox,
          h("div", { class: "row" },
            ...["pad", "zapper", "mat-b", "mouse"].map((p) => h("button", { type: "button", class: "btn small" + (plug === p ? " primary" : ""), onclick: () => { plug = p; if (p === "pad") delete script.plug; else script.plug = p; render(); } }, p)),
            h("span", { class: "spacer" }),
            h("button", { type: "button", class: "btn small", onclick: () => { script.title = frame - (frame % 6); toast(`Pinned title at f:${script.title}`); render(); } }, "Pin Title"),
            h("button", { type: "button", class: "btn primary small", onclick: () => { const f = frame - (frame % 6); script.snaps = [...new Set([...(script.snaps || []), f])].sort((a, b) => a - b); toast(`Pinned snap at f:${f}`); render(); } }, "Pin Snap"),
          ),
        ),
        h("div", { style: "display:flex;flex-direction:column;gap:10px" },
          h("div", { class: "card row" },
            ...["+6", "+30", "+60", "+300/4", "auto:30/6:right,up,left,down:a,b"].map((c) => h("button", { type: "button", class: "btn small", onclick: () => sendCmd(c) }, c.startsWith("auto") ? "Auto 30s" : c + "f")),
          ),
          h("div", { class: "card" },
            h("div", { class: "row", style: "justify-content:space-between" },
              h("div", { class: "dpad" },
                h("div"), h("button", { type: "button", onclick: () => sendCmd("up*20;+30") }, "U"), h("div"),
                h("button", { type: "button", onclick: () => sendCmd("left*20;+30") }, "L"), h("button", { type: "button", onclick: () => sendCmd("shot") }, "*"), h("button", { type: "button", onclick: () => sendCmd("right*20;+30") }, "R"),
                h("div"), h("button", { type: "button", onclick: () => sendCmd("down*20;+30") }, "D"), h("div"),
              ),
              h("div", { style: "display:flex;flex-direction:column;gap:6px;flex:1;margin-left:14px" },
                h("div", { class: "row" }, h("button", { type: "button", class: "btn small primary", style: "flex:1", onclick: () => sendCmd("a*6;+30") }, "A"), h("button", { type: "button", class: "btn small", style: "flex:1", onclick: () => sendCmd("b*6;+30") }, "B")),
                h("div", { class: "row" }, h("button", { type: "button", class: "btn small", style: "flex:1", onclick: () => sendCmd("start*6;+60") }, "Start"), h("button", { type: "button", class: "btn small", style: "flex:1", onclick: () => sendCmd("select*6;+30") }, "Select")),
              ),
            ),
            h("div", { class: "row", style: "margin-top:10px" }, cmdIn, h("button", { type: "button", class: "btn small primary", onclick: () => { if (cmdIn.value.trim()) sendCmd(cmdIn.value.trim()); } }, "Send")),
          ),
          h("div", { class: "card" },
            h("label", { class: "row", style: "font-size:12.5px;margin-bottom:8px" }, h("input", { type: "checkbox", checked: Boolean(script.beside), onchange: (e) => { script.beside = e.target.checked; render(); } }), 'Keep rule takes ("beside": true)'),
            h("pre", { class: "code" }, JSON.stringify(script, null, 2)),
          ),
        ),
      ),
      h("div", { class: "card", style: "margin-top:10px;padding:10px 12px" },
        h("div", { class: "mono faint", style: "font-size:11px;text-transform:uppercase" }, `Checkpoint Filmstrip (${shots.length}) - click to rewind`),
        stripEl,
      ),
    );
    if (shots.length > prevShotCount) stripEl.scrollLeft = stripEl.scrollWidth;
    else stripEl.scrollLeft = stripScrollLeft;
    prevShotCount = shots.length;

    const fitPlayViewport = () => {
      if (!active() || !vpBox.isConnected) return;
      const docTop = vpBox.getBoundingClientRect().top + window.scrollY;
      const maxH = Math.max(320, window.innerHeight - docTop - 210);
      vpBox.style.height = `${Math.floor(maxH)}px`;
      if (vpImg && vpImg.tagName === "IMG") {
        PD.fitImg(vpImg, vpBox.clientWidth, vpBox.clientHeight, 0);
      }
    };
    curPlayFit = fitPlayViewport;
    fitPlayViewport();
    schedulePlayFit();
  }
  PD.curCleanup = () => {
    alive = false;
    curPlayFit = null;
    if (playResizeRaf) { cancelAnimationFrame(playResizeRaf); playResizeRaf = 0; }
    if (playResizeObs) playResizeObs.disconnect();
    window.removeEventListener("resize", onPlayResize);
    if (session) api(`/api/play/${session.id}/close`, { method: "POST" }).catch(() => {});
  };
  render();
};

PD.viewers.formulas = async function (main, params) {
  const seq = PD.routeSeq;
  let alive = true;
  const active = () => alive && PD.routeSeq === seq;
  PD.curCleanup = () => { alive = false; };

  let selSys = params.get("system") || "";
  let selectedFormula = null;

  async function render() {
    const data = await api(`/api/formulas${selSys ? `?system=${encodeURIComponent(selSys)}` : ""}`);
    if (!active()) return;
    const loginIn = h("input", { class: "text mono", placeholder: "GitHub login (e.g. contributor)" });
    const refIn = h("input", { class: "text mono", placeholder: "Issue ref (e.g. #48)" });
    const subIn = h("textarea", { rows: 4, placeholder: "Paste submission JSON or issue body..." });

    mount(main,
      h("div", { class: "page-head" },
        h("div", null, h("h1", null, "Formulas & Verify"), h("p", null, "Deterministic replay recipes (zero images) and contributor submission verification.")),
        !PD.readOnly && h("div", { class: "row" },
          h("button", { type: "button", class: "btn small", onclick: async () => { try { await api("/api/formulas/export", { method: "POST", json: { system: selSys || undefined } }); toast("Formula export started."); } catch (e) { toast(e.message, true); } } }, "Export Formulas"),
          h("button", { type: "button", class: "btn primary small", disabled: !selSys, onclick: async () => { try { await api("/api/formulas/replay", { method: "POST", json: { system: selSys } }); toast(`Formula replay started for ${selSys}.`); } catch (e) { toast(e.message, true); } } }, "Replay Selected System"),
        ),
      ),
      h("div", { class: "tabs" },
        ...data.systems.map((s) => h("button", { type: "button", class: "tab" + (selSys === s.system ? " on" : ""), onclick: () => { selSys = s.system; selectedFormula = null; render(); } }, s.system, h("b", null, fmt(s.count))))
      ),
      h("div", { class: "grid-2" },
        h("div", { class: "card" },
          h("h2", { style: "font:600 16px var(--serif);margin-bottom:8px" }, selSys ? `${selSys} formulas` : "Select a system"),
          selectedFormula ? h("pre", { class: "code" }, JSON.stringify(selectedFormula, null, 2))
            : h("div", { style: "max-height:280px;overflow-y:auto;display:flex;flex-direction:column;gap:4px" },
                ...(data.sha1s || []).map((sha) => h("button", { type: "button", class: "btn small mono", style: "justify-content:flex-start", onclick: async () => {
                  const f = await api(`/api/formulas/${selSys}/${sha}`);
                  if (!active()) return;
                  selectedFormula = f;
                  render();
                } }, sha)),
              ),
        ),
        !PD.readOnly ? h("div", { class: "card" },
          h("h2", { style: "font:600 16px var(--serif);margin-bottom:10px" }, "Verify Contributor Submission"),
          h("div", { class: "wf-fields" },
            h("div", { class: "grid-2" }, loginIn, refIn),
            subIn,
            h("button", {
              type: "button", class: "btn primary small", onclick: async () => {
                try {
                  await api("/api/verify", { method: "POST", json: { by: loginIn.value.trim(), ref: refIn.value.trim() || undefined, submission: subIn.value } });
                  toast("Verification job launched.");
                  location.hash = "#/capture";
                } catch (e) { toast(e.message, true); }
              }
            }, "Run verify"),
          ),
        ) : h("div", { class: "card empty" }, h("p", null, "Read-only mode disables formula exports and verify jobs.")),
      ),
    );
  }
  await render();
};

PD.viewers.cores = async function (main) {
  const seq = PD.routeSeq;
  let alive = true;
  const active = () => alive && PD.routeSeq === seq;
  PD.curCleanup = () => { alive = false; };

  const [cData, lData] = await Promise.all([api("/api/cores"), api("/api/lists")]);
  if (!active()) return;
  const tosecIn = h("input", { class: "text mono", placeholder: "/path/to/unzipped-tosec-dats" });
  const arcIn = h("input", { class: "text mono", placeholder: "Source romset folders (comma-separated)" });
  const arcOut = h("input", { class: "text mono", placeholder: "Output folder for rebuilt sets" });
  const adoptName = h("select", null, ...cData.cores.map((c) => h("option", { value: c.name }, c.name)));
  const adoptFile = h("input", { class: "text mono", placeholder: "/path/to/core_libretro.so" });
  const adoptLic = h("input", { class: "text mono", placeholder: "/path/to/LICENSE" });

  mount(main,
    h("div", { class: "page-head" },
      h("div", null, h("h1", null, "Cores, BIOS & Dump Lists"), h("p", null, `Cores folder: ${cData.cores_dir}${cData.bios_dir ? ` | BIOS: ${cData.bios_dir}` : ""}`)),
      !PD.readOnly && h("button", { type: "button", class: "btn small", onclick: async () => {
        try { await api("/api/config", { method: "POST", json: { allow_noncommercial: !cData.allow_noncommercial } }); toast("Updated non-commercial opt-in."); if (active()) PD.viewers.cores(main); } catch (e) { toast(e.message, true); }
      } }, `Non-commercial opt-in: ${cData.allow_noncommercial ? "ON" : "OFF"}`),
    ),
    h("div", { class: "tbl-wrap" }, h("table", null,
      h("thead", null, h("tr", null, h("th", null, "Core"), h("th", null, "Systems"), h("th", null, "Pin"), h("th", null, "Licence"), h("th", null, "BIOS"), h("th", { class: "num" }, "Action"))),
      h("tbody", null, ...cData.cores.map((c) => h("tr", null,
        h("td", { class: "mono" }, h("b", null, c.name)),
        h("td", { class: "mono faint" }, c.systems.join(", ")),
        h("td", { class: "mono" }, c.commit, c.patches ? h("span", { class: "pill plum", style: "margin-left:5px" }, `${c.patches}p`) : null),
        h("td", null, h("span", { class: "pill " + (c.noncommercial ? "warn" : "good") }, c.noncommercial ? "non-comm" : c.licence)),
        h("td", { class: "mono", style: "font-size:11px" }, c.bios.length ? c.bios.map((b) => h("span", { style: `margin-right:6px;color:${b.present ? "var(--good)" : "var(--bad)"}` }, `${b.name} ${b.present ? "ok" : "miss"}`)) : h("span", { class: "faint" }, "none")),
        h("td", { class: "num" }, !PD.readOnly ? h("button", {
          type: "button", class: "btn small " + (c.at_pin ? "" : "primary"),
          onclick: async () => {
            try {
              await api("/api/cores/build", { method: "POST", json: { cores: [c.name], acknowledge_noncommercial: c.noncommercial && cData.allow_noncommercial } });
              toast(`Build queued for ${c.name}.`);
              location.hash = "#/capture";
            } catch (e) { toast(e.message, true); }
          }
        }, c.at_pin ? "Rebuild" : "Build") : h("span", { class: "pill " + (c.at_pin ? "good" : "") }, c.at_pin ? "pinned" : "missing")),
      ))),
    )),
    h("div", { class: "grid-3", style: "margin-top:14px" },
      h("div", { class: "card wf-fields" },
        h("b", { style: "font-family:var(--serif);font-size:16px" }, "libretro-database DATs"),
        h("span", { class: "mono dim", style: "font-size:12px" }, `${fmt(lData.libretro_files)} list files kept`),
        !PD.readOnly && h("button", { type: "button", class: "btn small", onclick: async () => { try { await api("/api/lists/update", { method: "POST", json: {} }); toast("DAT update started."); } catch (e) { toast(e.message, true); } } }, "Update DATs"),
      ),
      h("div", { class: "card wf-fields" },
        h("b", { style: "font-family:var(--serif);font-size:16px" }, "TOSEC Pack"),
        h("span", { class: "mono dim", style: "font-size:12px" }, `${fmt(lData.tosec_files)} indexed pack files`),
        !PD.readOnly && tosecIn,
        !PD.readOnly && h("button", { type: "button", class: "btn small", onclick: async () => { try { await api("/api/lists/tosec", { method: "POST", json: { dir: tosecIn.value.trim() } }); toast("TOSEC import started."); } catch (e) { toast(e.message, true); } } }, "Import TOSEC"),
      ),
      h("div", { class: "card wf-fields" },
        h("b", { style: "font-family:var(--serif);font-size:16px" }, "Arcade Sets (MAME)"),
        h("span", { class: "mono dim", style: "font-size:12px" }, lData.arcade_present ? "arcade list ready" : "CRC-32 set rebuilder"),
        !PD.readOnly && arcIn,
        !PD.readOnly && arcOut,
        !PD.readOnly && h("button", { type: "button", class: "btn small primary", onclick: async () => { try { await api("/api/arcade/sets", { method: "POST", json: { folders: arcIn.value.split(",").map((x) => x.trim()).filter(Boolean), out: arcOut.value.trim() } }); toast("Arcade rebuild started."); } catch (e) { toast(e.message, true); } } }, "Rebuild Sets"),
      ),
    ),
    !PD.readOnly && h("div", { class: "card", style: "margin-top:14px" },
      h("h2", { style: "font:600 16px var(--serif);margin-bottom:8px" }, "Adopt Prebuilt Core"),
      h("div", { class: "grid-3" }, adoptName, adoptFile, adoptLic),
      h("div", { class: "row", style: "margin-top:10px" },
        h("span", { class: "dim", style: "font-size:12px" }, "Records a core built outside `cores build` at its pinned commit."),
        h("span", { class: "spacer" }),
        h("button", {
          type: "button", class: "btn small", onclick: async () => {
            try {
              await api("/api/cores/adopt", { method: "POST", json: { name: adoptName.value, file: adoptFile.value.trim(), licence: adoptLic.value.trim() } });
              toast(`Adopt queued for ${adoptName.value}.`);
              location.hash = "#/capture";
            } catch (e) { toast(e.message, true); }
          }
        }, "Adopt Core"),
      ),
    ),
  );
};

PD.viewers.publish = async function (main) {
  const seq = PD.routeSeq;
  let alive = true;
  const active = () => alive && PD.routeSeq === seq;
  PD.curCleanup = () => { alive = false; };

  const [sib, diff] = await Promise.all([api("/api/sibling"), api("/api/publish/diff")]);
  if (!active()) return;
  PD.sibling = sib;
  PD.publishDiff = diff;
  updateRail();
  const tdSys = h("input", { class: "text mono", placeholder: "system (e.g. nes)" });
  const tdGame = h("input", { class: "text", placeholder: "game title" });
  const tdRef = h("input", { class: "text mono", placeholder: "ref (#12)" });
  const mergeIn = h("input", { class: "text mono", placeholder: "Other work folders (comma-separated)" });
  const m = diff.masters || {};
  const mastersCard = h("div", { class: "card wf-fields", style: "margin-bottom:14px" },
    h("div", { class: "row" },
      h("h2", { style: "font:600 18px var(--serif)" }, "Maintainer / Masters & Pressings"),
      m.configured && h("span", { class: "pill " + (m.fair_use_ok ? "good" : "bad") }, m.fair_use_ok ? "Fair-use OK" : "Gate failed"),
      m.configured && m.latest_pressing && h("span", { class: "pill teal" }, `Pressing ${m.latest_pressing}`),
    ),
    m.configured && h("div", { class: "kpis", style: "margin-bottom:4px" },
      h("div", { class: "kpi teal" }, h("div", { class: "lbl" }, "Latest Pressing"), h("div", { class: "val" }, m.latest_pressing || "none"), h("div", { class: "sub" }, m.latest_pressing ? `tag pressing/${m.latest_pressing}` : "no pressing/* tag yet")),
      h("div", { class: "kpi teal" }, h("div", { class: "lbl" }, "Released Games"), h("div", { class: "val" }, fmt(m.released_games || 0)), h("div", { class: "sub" }, `${fmt(m.released_takes || 0)} takes`)),
      h("div", { class: "kpi" }, h("div", { class: "lbl" }, "In Masters"), h("div", { class: "val" }, fmt(m.staged_games || 0)), h("div", { class: "sub" }, m.latest_pressing ? `${fmt(m.staged_takes || 0)} takes | ${fmt(Math.max(0, (m.staged_games || 0) - (m.released_games || 0)))} new since ${m.latest_pressing}` : `${fmt(m.staged_takes || 0)} takes`)),
      h("div", { class: "kpi good" }, h("div", { class: "lbl" }, "Ready to Publish"), h("div", { class: "val" }, fmt(m.unreleased_games || 0)), h("div", { class: "sub" }, "finished, not in masters")),
    ),
    !m.configured && h("p", { class: "dim", style: "font-size:12.5px" }, "Configure masters_dir (--masters) to track pressing tags, staged games, and publish into Deep-Cuts/masters."),
    h("div", { class: "row" }, ...Object.entries(diff.refused_by || {}).map(([k, n]) => h("span", { class: "pill" }, `${k}: ${fmt(n)}`))),
    !PD.readOnly && m.configured && h("div", { class: "row" },
      h("button", { type: "button", class: "btn small primary", onclick: async () => { try { await api("/api/publish/repo", { method: "POST", json: {} }); toast("Publish to masters started."); } catch (e) { toast(e.message, true); } } }, "Publish to Masters"),
      h("button", { type: "button", class: "btn small", onclick: async () => { try { const r = await api("/api/takedown/check", { method: "POST", json: {} }); toast(r.ok ? `withdrawn.tsv OK (${r.count} lines)` : r.issues.join("; "), !r.ok); } catch (e) { toast(e.message, true); } } }, "Check Takedowns"),
    ),
    !PD.readOnly && h("div", { class: "wf-fields", style: "margin-top:6px" },
      h("div", { class: "grid-3" }, tdSys, tdGame, tdRef),
      h("button", {
        type: "button", class: "btn small", onclick: async () => {
          try {
            const r = await api("/api/takedown/preview", { method: "POST", json: { system: tdSys.value, game: tdGame.value, ref: tdRef.value } });
            if (!active()) return;
            openModal("Takedown Lines Preview", h("pre", { class: "code" }, (r.lines || []).join("\n") || "No matching dumps."));
          } catch (e) { toast(e.message, true); }
        }
      }, "Preview Takedown Lines"),
    ),
  );
  const ownCard = h("div", { class: "card", style: "margin-bottom:14px" },
    h("div", { class: "row", style: diff.frames_out_configured ? "margin-bottom:12px" : "" },
      h("h2", { style: "font:600 18px var(--serif)" }, "Your Liner Notes (publish --own)"),
      diff.frames_out_configured && h("span", { class: "pill warn" }, diff.has_not_for_upload ? "NOT-FOR-UPLOAD present" : "NOT-FOR-UPLOAD written on sync"),
    ),
    diff.frames_out_configured
      ? h("div", { class: "kpis", style: "margin-bottom:0" },
          h("div", { class: "kpi plum" }, h("div", { class: "lbl" }, "New Takes"), h("div", { class: "val" }, `+${fmt(diff.new_takes)}`), h("div", { class: "sub" }, `${fmt(diff.candidate_takes)} total local`)),
          h("div", { class: "kpi" }, h("div", { class: "lbl" }, "Removed"), h("div", { class: "val" }, fmt(diff.removed_takes)), h("div", { class: "sub" }, `${fmt(diff.existing_takes)} in index.tsv`)),
          h("div", { class: "kpi" }, h("div", { class: "lbl" }, "Rotations"), h("div", { class: "val" }, fmt(diff.rotations)), h("div", { class: "sub" }, "rotate.tsv")),
          h("div", { class: "kpi warn" }, h("div", { class: "lbl" }, "Adult Flags"), h("div", { class: "val" }, fmt(diff.adult_flags)), h("div", { class: "sub" }, "adult.tsv")),
        )
      : h("p", { class: "dim", style: "font-size:12.5px;margin-top:6px" }, "Configure frames_out_dir (--frames-out) to push local unreviewed frames straight to your own Liner Notes instance."),
  );

  mount(main,
    h("div", { class: "page-head" },
      h("div", null, h("h1", null, "Publish & Liner Notes Bridge"), h("p", null, "Stage reviewed frames into masters, track pressings, or sync straight to your own Liner Notes.")),
      !PD.readOnly && diff.frames_out_configured && h("button", {
        type: "button", class: "btn primary", onclick: async () => {
          try { await api("/api/publish/own", { method: "POST", json: {} }); toast("Syncing --own frames to Liner Notes."); location.hash = "#/capture"; } catch (e) { toast(e.message, true); }
        }
      }, "Sync to Liner Notes"),
    ),
    h("div", { class: "card topo", style: "margin-bottom:14px" },
      h("div", { class: "topo-node ln" },
        h("img", { src: "/assets/liner-mark.svg", width: 34, height: 34, alt: "" }),
        h("b", null, "Liner Notes"),
        h("span", { class: "mono faint", style: "font-size:11px" }, sib.liner_notes.configured ? (sib.liner_notes.reachable ? "DC-01 | online" : "DC-01 | offline") : "optional sibling"),
      ),
      h("div", { style: "display:flex;flex-direction:column;gap:7px" },
        h("div", { class: "topo-pipe" }, "shared /roms (read-only)"),
        h("div", { class: "topo-pipe", style: "color:var(--amber);border-color:rgba(242,166,90,0.35)" }, "pulls games/*.tsv & missing shelf list"),
        h("div", { class: "topo-pipe", style: "color:var(--good);border-color:rgba(143,201,139,0.35)" }, "pushes frames/index.tsv (--own, NOT-FOR-UPLOAD)"),
      ),
      h("div", { class: "topo-node pd" },
        h("img", { src: "/assets/mark.svg", width: 34, height: 34, alt: "" }),
        h("b", null, "Picture Disc"),
        h("span", { class: "mono faint", style: "font-size:11px" }, "DC-03 | Studio"),
      ),
    ),
    m.configured ? [mastersCard, ownCard] : [ownCard, mastersCard],
    h("div", { class: "card wf-fields" },
      h("h2", { style: "font:600 17px var(--serif)" }, "Merge Work Folders"),
      h("p", { class: "dim", style: "font-size:12.5px" }, "Combine shard work folders from batch --share into this studio work folder."),
      !PD.readOnly && mergeIn,
      !PD.readOnly && h("button", {
        type: "button", class: "btn small", onclick: async () => {
          try {
            await api("/api/merge", { method: "POST", json: { from: mergeIn.value.split(",").map((x) => x.trim()).filter(Boolean) } });
            toast("Merge job started.");
            location.hash = "#/capture";
          } catch (e) { toast(e.message, true); }
        }
      }, "Run Merge"),
    ),
  );
};
