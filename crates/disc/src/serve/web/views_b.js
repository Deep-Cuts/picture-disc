/* Views: Capture Queue/Scanner/Cost (#/capture) and Unified Review Workbench (#/review). */
"use strict";

PD.viewers.capture = async function (main, params) {
  let tab = params.get("tab") || "queue";
  let scanSys = params.get("system") || "";
  let scanState = "all";
  let scanQ = params.get("q") || "";

  async function render() {
    const header = h("div", { class: "page-head" },
      h("div", null, h("h1", null, "Capture & Library"), h("p", null, "Run paced headless batches, scan ROMs, run search variants, and track CPU cost.")),
      h("div", { class: "tabs", style: "margin:0" },
        h("button", { type: "button", class: "tab" + (tab === "queue" ? " on" : ""), onclick: () => { tab = "queue"; render(); } }, "Workers & Queue"),
        h("button", { type: "button", class: "tab" + (tab === "scan" ? " on" : ""), onclick: () => { tab = "scan"; render(); } }, "Library Scanner"),
        h("button", { type: "button", class: "tab" + (tab === "cost" ? " on" : ""), onclick: () => { tab = "cost"; render(); } }, "Cost & Telemetry"),
      ),
    );

    if (tab === "queue") {
      const jobsRes = await api("/api/jobs");
      PD.jobs = jobsRes.jobs || [];
      updateRail();
      const sysSel = h("select", { id: "b-sys" },
        h("option", { value: "" }, "All systems"),
        ...PD.systems.map((s) => h("option", { value: s.id }, `${s.name} (${s.id})`))
      );
      const jobsIn = h("input", { class: "text mono", type: "number", min: "1", max: "32", value: String((PD.config && PD.config.default_jobs) || 4), style: "width:76px" });
      const paceIn = h("input", { class: "text mono", type: "number", step: "0.1", min: "0", max: "10", value: String((PD.config && PD.config.default_pace) ?? 1.0), style: "width:76px" });
      const launcher = !PD.readOnly ? h("div", { class: "card" },
        h("div", { class: "row" },
          sysSel, jobsIn, h("span", { class: "mono faint", style: "font-size:11px" }, "jobs"),
          paceIn, h("span", { class: "mono faint", style: "font-size:11px" }, "pace"),
          h("button", {
            type: "button", class: "btn primary small", onclick: async () => {
              try {
                await api("/api/jobs/batch", { method: "POST", json: { system: sysSel.value || undefined, jobs: Number(jobsIn.value) || 4, pace: Number(paceIn.value), by_game: true } });
                toast("Batch capture started.");
              } catch (e) { toast(e.message, true); }
            }
          }, "Start Batch"),
          h("button", {
            type: "button", class: "btn small", onclick: async () => {
              if (!sysSel.value) return toast("Pick a system first for search variants.", true);
              try {
                await api("/api/jobs/search", { method: "POST", json: { system: sysSel.value, jobs: Number(jobsIn.value) || 4 } });
                toast(`Search started for ${sysSel.value}.`);
              } catch (e) { toast(e.message, true); }
            }
          }, "Search Variants"),
          h("button", {
            type: "button", class: "btn small", onclick: async () => {
              if (!sysSel.value) return toast("Pick a system first to apply search.", true);
              try {
                await api("/api/jobs/search/apply", { method: "POST", json: { system: sysSel.value } });
                toast(`Applying search stage for ${sysSel.value}.`);
              } catch (e) { toast(e.message, true); }
            }
          }, "Apply Search"),
          h("button", {
            type: "button", class: "btn small", onclick: async () => {
              if (!sysSel.value) return toast("Pick a system first for dev more.", true);
              try {
                await api("/api/jobs/more", { method: "POST", json: { system: sysSel.value, jobs: Number(jobsIn.value) || 4 } });
                toast(`Top-up (dev more) started for ${sysSel.value}.`);
              } catch (e) { toast(e.message, true); }
            }
          }, "Top Up Short"),
        ),
      ) : null;

      const listEl = h("div", { id: "jobs-list", style: "display:flex;flex-direction:column;gap:10px;margin-top:12px" });
      const drawJobs = () => {
        if (!PD.jobs.length) {
          listEl.replaceChildren(h("div", { class: "card empty" }, h("h2", null, "No jobs yet"), h("p", null, "Launch a scan, batch, search, build, or sync job to watch live output here.")));
          return;
        }
        listEl.replaceChildren(...PD.jobs.map((j) => {
          const pct = j.total > 0 ? Math.round((j.done / j.total) * 100) : (j.state === "done" ? 100 : 0);
          const badgeCls = j.state === "done" ? "good" : j.state === "failed" ? "bad" : j.state === "paused" ? "warn" : "plum";
          return h("div", { class: "card" },
            h("div", { class: "row" },
              h("b", { style: "font-family:var(--serif);font-size:15px" }, j.label),
              h("span", { class: `pill ${badgeCls}` }, j.state),
              j.total > 0 && h("span", { class: "mono dim", style: "font-size:11.5px" }, `${j.done} / ${j.total} (${pct}%)`),
              h("span", { class: "spacer" }),
              !PD.readOnly && j.state === "running" && h("button", { type: "button", class: "btn small", onclick: () => api(`/api/jobs/${j.id}/pause`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "Pause"),
              !PD.readOnly && j.state === "paused" && h("button", { type: "button", class: "btn small", onclick: () => api(`/api/jobs/${j.id}/resume`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "Resume"),
              !PD.readOnly && (j.state === "running" || j.state === "paused") && h("button", { type: "button", class: "btn small danger", onclick: () => api(`/api/jobs/${j.id}/cancel`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "Cancel"),
            ),
            h("div", { class: "bar " + (j.state === "done" ? "good" : j.state === "paused" ? "warn" : "") }, h("i", { style: `width:${j.total ? pct : (j.state === "running" ? 45 : pct)}%` })),
            j.current ? h("p", { class: "mono faint", style: "font-size:11.5px;margin-top:6px" }, j.current) : null,
            (j.logs && j.logs.length) ? h("pre", { class: "log-box", id: `log-${j.id}`, style: "margin-top:8px" }, j.logs.slice(-18).join("\n")) : null,
          );
        }));
      };
      drawJobs();
      window.onPDJobs = drawJobs;
      window.onPDJobLog = (d) => {
        const box = document.getElementById(`log-${d.id}`);
        const job = PD.jobs.find((j) => j.id === d.id);
        if (box && job) { box.textContent = job.logs.slice(-18).join("\n"); box.scrollTop = box.scrollHeight; }
      };
      main.replaceChildren(header, launcher, listEl);
    } else if (tab === "scan") {
      const qs = new URLSearchParams({ system: scanSys, state: scanState, q: scanQ, limit: "200" });
      const data = await api(`/api/scan?${qs}`);
      const qIn = h("input", { class: "text", type: "search", placeholder: "Filter filename or SHA-1...", value: scanQ });
      const sysSel = h("select", null,
        h("option", { value: "" }, "All systems"),
        ...PD.systems.map((s) => h("option", { value: s.id, selected: s.id === scanSys }, s.name))
      );
      sysSel.addEventListener("change", () => { scanSys = sysSel.value; render(); });
      qIn.addEventListener("keydown", (e) => { if (e.key === "Enter") { scanQ = qIn.value; render(); } });
      const chips = ["all", "captured", "missing", "retry", "waiting", "excluded"].map((st) =>
        h("button", { type: "button", class: "tab" + (scanState === st ? " on" : ""), onclick: () => { scanState = st; render(); } },
          st, h("b", null, fmt((data.counts || {})[st] || 0)))
      );
      const rows = (data.rows || []).map((r) => h("tr", null,
        h("td", null, h("b", null, r.name)),
        h("td", { class: "mono" }, r.system),
        h("td", { class: "mono faint" }, shortSha(r.sha1)),
        h("td", null, h("span", { class: "pill " + (r.list === "unidentified" ? "bad" : r.list === "title-match" ? "amber" : "good") }, r.list)),
        h("td", null, h("span", { class: "pill " + (r.state === "captured" ? "good" : r.state === "excluded" ? "bad" : "plum") }, r.state)),
        h("td", { class: "num" }, !PD.readOnly && r.state !== "excluded" ? h("div", { class: "row", style: "justify-content:flex-end" },
          h("button", {
            type: "button", class: "btn small primary", onclick: async () => {
              try {
                await api("/api/jobs/capture", { method: "POST", json: { sha1: r.sha1, system: r.system } });
                toast(`Queued capture for ${r.name}.`);
              } catch (e) { toast(e.message, true); }
            }
          }, "Capture"),
          h("a", { class: "btn small", href: `#/play/${r.system}/${r.sha1}` }, "Play"),
        ) : h("span", { class: "faint mono" }, r.state === "excluded" ? "locked" : "-")),
      ));
      main.replaceChildren(header,
        h("div", { class: "row", style: "margin-bottom:10px" },
          sysSel, qIn,
          h("button", { type: "button", class: "btn small", onclick: () => { scanQ = qIn.value; render(); } }, "Filter"),
          h("span", { class: "spacer" }),
          !PD.readOnly && h("button", {
            type: "button", class: "btn primary small", onclick: async () => {
              try {
                await api("/api/scan", { method: "POST", json: { system: scanSys || undefined } });
                toast("Library rescan started.");
                tab = "queue"; render();
              } catch (e) { toast(e.message, true); }
            }
          }, "Scan Library Now"),
        ),
        h("div", { class: "tabs" }, ...chips),
        h("div", { class: "tbl-wrap" }, h("table", null,
          h("thead", null, h("tr", null, h("th", null, "File"), h("th", null, "Sys"), h("th", null, "SHA-1"), h("th", null, "ID Source"), h("th", null, "State"), h("th", { class: "num" }, "Actions"))),
          h("tbody", null, ...rows),
        )),
      );
    } else {
      const c = await api("/api/cost");
      const maxCpu = Math.max(...(c.systems || []).map((s) => s.avg_cpu_s || 0), 1);
      main.replaceChildren(header,
        h("div", { class: "kpis" },
          h("div", { class: "kpi" }, h("div", { class: "lbl" }, "Total CPU"), h("div", { class: "val" }, `${(c.cpu_seconds / 3600).toFixed(1)}h`), h("div", { class: "sub" }, `${fmt(c.total_runs)} attempts`)),
          h("div", { class: "kpi plum" }, h("div", { class: "lbl" }, "Avg / Dump"), h("div", { class: "val" }, `${c.avg_cpu_seconds.toFixed(1)}s`), h("div", { class: "sub" }, "runs.tsv log")),
          h("div", { class: "kpi good" }, h("div", { class: "lbl" }, "Success Rate"), h("div", { class: "val" }, `${c.success_rate.toFixed(1)}%`), h("div", { class: "sub" }, `${fmt(c.failed)} failed`)),
          h("div", { class: "kpi teal" }, h("div", { class: "lbl" }, "Peak RSS"), h("div", { class: "val" }, `${Math.round(c.peak_mb)} MB`), h("div", { class: "sub" }, "highest worker")),
        ),
        h("div", { class: "card" },
          h("h2", { style: "font:600 17px var(--serif);margin-bottom:12px" }, "Average CPU seconds per dump"),
          ...(c.systems || []).map((s) => h("div", { class: "chart-row" },
            h("span", null, s.system),
            h("div", { class: "chart-track" }, h("div", { class: "chart-fill", style: `width:${(s.avg_cpu_s / maxCpu) * 100}%` })),
            h("span", { style: "text-align:right;color:var(--dim)" }, `${s.avg_cpu_s.toFixed(2)}s (${fmt(s.runs)})`),
          )),
        ),
      );
    }
  }
  await render();
};

PD.viewers.review = async function (main, targetArg, params) {
  const target = targetArg || (PD.overview && PD.overview.systems && PD.overview.systems[0] ? PD.overview.systems[0].id : (PD.systems[0] ? PD.systems[0].id : "nes"));
  let list = params.get("list") || "unchecked";
  let set = params.get("set") || "";
  let only = params.get("only") || "";
  let gridMode = false;
  let data = null;
  let idx = 0;
  let replayData = null;
  let draft = null;
  let undoStack = [];

  function initDraft(g) {
    if (!g) return null;
    const tList = (g.title_picks || []).map((t) => ({ take: t, more: Boolean(g.need_title && g.title_picks[0] === t) }));
    const pList = (g.play_picks || []).map((t) => ({ take: t, more: Boolean(g.need_play && g.play_picks[0] === t) }));
    const bads = (g.marks || []).filter((m) => m.verdict === "bad").map((m) => ({ kind: m.kind, take: m.take, reason: m.reason || "" }));
    return {
      title: tList,
      snap: pList,
      bad: bads,
      none_title: tList.length === 0 && (g.marks || []).some((m) => m.kind === "title" && m.verdict === "none"),
      none_snap: pList.length === 0 && (g.marks || []).some((m) => m.kind === "snap" && m.verdict === "none"),
    };
  }

  function pushUndo() {
    undoStack.push(JSON.stringify(draft));
    if (undoStack.length > 25) undoStack.shift();
  }

  async function load() {
    const qs = new URLSearchParams({ list, limit: "400" });
    if (set) qs.set("set", set);
    if (only) qs.set("only", only);
    data = await api(`/api/review/${encodeURIComponent(target)}?${qs}`);
    if (idx >= data.games.length) idx = Math.max(0, data.games.length - 1);
    draft = initDraft(data.games[idx]);
    undoStack = [];
    draw();
  }

  async function commitVerdicts(g, nextAfter) {
    try {
      await api("/api/verdicts", {
        method: "POST",
        json: {
          system: g.system,
          sha1: g.sha1,
          title: draft.title,
          snap: draft.snap,
          bad: draft.bad,
          none_title: draft.none_title,
          none_snap: draft.none_snap,
        },
      });
      toast(`Saved verdicts for ${g.name}.`);
      if (nextAfter && idx + 1 < data.games.length) {
        idx++;
        draft = initDraft(data.games[idx]);
        undoStack = [];
        draw();
      } else {
        await load();
      }
    } catch (e) { toast(e.message, true); }
  }

  function frameUrl(g, take) {
    return `/frames/${g.system}/${g.sha1}/${take}.png`;
  }

  function draw() {
    const sysSel = h("select", { onchange: (e) => { location.hash = `#/review/${e.target.value}`; } },
      h("option", { value: "adult", selected: target === "adult" }, "Adult-tagged"),
      ...PD.systems.map((s) => h("option", { value: s.id, selected: s.id === target }, `${s.name} (${s.id})`)),
    );
    const listTabs = ["unchecked", "new", "pending", "blocked", "finished", "adult", "all"].map((k) =>
      h("button", { type: "button", class: "tab" + (list === k ? " on" : ""), onclick: () => { list = k; idx = 0; load(); } },
        k === "new" ? "New picks" : k === "blocked" ? "With a reason" : k[0].toUpperCase() + k.slice(1),
        h("b", null, fmt((data.counts || {})[k] || 0)))
    );

    const top = h("div", { class: "page-head" },
      h("div", { class: "row" },
        h("h1", null, set ? `Set: ${set}` : target === "adult" ? "Adult Games" : "Review Workbench"),
        sysSel,
      ),
      h("div", { class: "row" },
        h("button", { type: "button", class: "btn small", onclick: () => { idx = Math.max(0, idx - 1); draft = initDraft(data.games[idx]); draw(); } }, "Prev"),
        h("span", { class: "mono dim", style: "font-size:12px" }, data.games.length ? `${idx + 1} / ${data.games.length}` : "0 / 0"),
        h("button", { type: "button", class: "btn small", onclick: () => { idx = Math.min(data.games.length - 1, idx + 1); draft = initDraft(data.games[idx]); draw(); } }, "Next"),
        h("button", { type: "button", class: "btn small" + (gridMode ? " primary" : ""), onclick: () => { gridMode = !gridMode; draw(); } }, gridMode ? "Bucket View" : "Grid"),
      ),
    );

    if (!data.games.length) {
      main.replaceChildren(top, h("div", { class: "tabs" }, ...listTabs), h("div", { class: "card empty" }, h("h2", null, "Nothing in this list"), h("p", null, "Switch lists above or run a capture batch.")));
      return;
    }

    if (gridMode) {
      main.replaceChildren(top, h("div", { class: "tabs" }, ...listTabs),
        h("div", { class: "sheet-grid" }, ...data.games.map((g, i) =>
          h("div", { class: "sg-card", onclick: () => { idx = i; gridMode = false; draft = initDraft(g); draw(); } },
            h("div", { class: "sg-pair" },
              g.title_picks[0] ? h("img", { src: frameUrl(g, g.title_picks[0]), class: "px", loading: "lazy", alt: "" }) : h("div"),
              g.play_picks[0] ? h("img", { src: frameUrl(g, g.play_picks[0]), class: "px", loading: "lazy", alt: "" }) : h("div"),
            ),
            h("div", { class: "sg-meta" },
              h("b", null, g.name),
              h("span", { class: "pill " + (g.status === "finished" ? "good" : g.status === "pending" ? "warn" : "") }, `${g.title_picks.length}+${g.play_picks.length}`),
            ),
          )
        ))
      );
      return;
    }

    const g = data.games[idx];
    const allKnown = [...g.takes, ...g.rejects, ...g.contributed];
    const findTake = (tid) => allKnown.find((t) => t.take === tid);
    const lbItems = [
      ...draft.title.map((x) => ({ src: frameUrl(g, x.take), label: `Title ${x.take}`, rotate: g.rotate })),
      ...draft.snap.map((x, i) => ({ src: frameUrl(g, x.take), label: `Play #${i + 1} ${x.take}`, rotate: g.rotate })),
    ];

    const moveToKind = (fromKind, tid, toKind) => {
      pushUndo();
      draft[fromKind] = draft[fromKind].filter((x) => x.take !== tid);
      if (toKind === "title") {
        draft.none_title = false;
        draft.title = [{ take: tid, more: false }];
      } else if (toKind === "snap") {
        draft.none_snap = false;
        draft.snap = draft.snap.filter((x) => x.take !== tid);
        draft.snap.push({ take: tid, more: false });
        if (draft.snap.length > 4) draft.snap.length = 4;
      } else {
        draft.bad.push({ kind: fromKind, take: tid, reason: "" });
      }
      draw();
    };

    const openTakeInspector = async (tid) => {
      try {
        const detail = await api(`/api/review/${encodeURIComponent(g.system)}/${encodeURIComponent(g.sha1)}`);
        const rep = detail.report || {};
        const match = [...(rep.takes || []), ...(rep.rejects || []), ...(rep.contributed || [])].find((t) => t.take === tid);
        const body = h("div", { class: "wf-fields" },
          h("div", { class: "row" },
            h("img", { src: frameUrl(g, tid), class: "px", style: "max-width:220px;max-height:180px;border:1px solid var(--line);border-radius:6px", alt: tid }),
            h("div", { class: "mono dim", style: "font-size:11.5px;display:flex;flex-direction:column;gap:4px" },
              h("span", null, `take: ${tid}`),
              h("span", null, `frame: ${match && match.frame != null ? match.frame : "?"}`),
              h("span", null, `kind: ${match ? match.kind : "?"}`),
              h("span", null, `line: ${match && match.line ? match.line : "-"}`),
              h("span", null, `score: ${match && match.score != null ? match.score : "-"}`),
              match && match.reason ? h("span", { style: "color:var(--bad)" }, `reason: ${match.reason}`) : null,
            ),
          ),
          h("pre", { class: "code", style: "max-height:260px" }, JSON.stringify(match || { take: tid }, null, 2)),
        );
        openModal(`Take Inspector: ${tid}`, body);
      } catch (e) { toast(e.message, true); }
    };

    const makeTile = (kind, item, i) => {
      const info = findTake(item.take) || {};
      const img = h("img", { src: frameUrl(g, item.take), class: "px", alt: item.take, onclick: () => {
        const offset = kind === "title" ? i : draft.title.length + i;
        openLightbox(lbItems, offset);
      } });
      if (g.rotate) img.style.transform = `rotate(${g.rotate}deg)`;
      return h("div", {
        class: "frame-tile" + (i === 0 ? " best" : ""),
        draggable: !PD.readOnly,
        ondragstart: (e) => e.dataTransfer.setData("text/plain", JSON.stringify({ kind, take: item.take })),
      },
        h("div", { class: "frame-ctrls" },
          h("button", { type: "button", class: "fc-btn", title: "Inspect take facts", onclick: () => openTakeInspector(item.take) }, "i"),
          !PD.readOnly && kind === "snap" && i > 0 && h("button", { type: "button", class: "fc-btn", title: "Promote", onclick: () => { pushUndo(); const [x] = draft.snap.splice(i, 1); draft.snap.splice(i - 1, 0, x); draw(); } }, "^"),
          !PD.readOnly && h("button", { type: "button", class: "fc-btn", title: "Move to other bucket", onclick: () => moveToKind(kind, item.take, kind === "title" ? "snap" : "title") }, kind === "title" ? "P" : "T"),
          !PD.readOnly && h("button", { type: "button", class: "fc-btn", title: "Turn down", onclick: () => moveToKind(kind, item.take, "bad") }, "x"),
        ),
        img,
        h("div", { class: "frame-cap" }, h("b", null, i === 0 ? (item.more ? "best*" : "best") : `@${i + 1}`), h("span", null, info.frame != null ? `f:${info.frame}` : shortSha(item.take))),
      );
    };

    const inDraft = new Set([...draft.title.map((x) => x.take), ...draft.snap.map((x) => x.take)]);
    const turnedDown = allKnown.filter((t) => !inDraft.has(t.take));

    const flagBtn = (label, active, fn) => h("button", { type: "button", class: "btn small" + (active ? " primary" : ""), onclick: fn }, label);

    const openReasonModal = () => {
      const sel = h("select", null, ...(data.reason_codes || []).map((rc) => h("option", { value: rc.code, selected: g.reason && g.reason.code === rc.code }, `${rc.code}: ${rc.label}`)));
      const why = h("input", { class: "text", value: (g.reason && g.reason.why) || "", placeholder: "Short factual reason..." });
      openModal("Block Reason", h("div", { class: "wf-fields" }, h("label", { class: "field" }, "Code", sel), h("label", { class: "field" }, "Explanation", why)), [
        g.reason && h("button", { type: "button", class: "btn danger", onclick: async () => { try { await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, reason: null } }); closeModal(); load(); } catch (e) { toast(e.message, true); } } }, "Clear Reason"),
        h("button", { type: "button", class: "btn primary", onclick: async () => { try { await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, reason: { code: sel.value, why: why.value } } }); closeModal(); load(); } catch (e) { toast(e.message, true); } } }, "Save Reason"),
      ]);
    };

    const acts = !PD.readOnly ? h("div", { class: "card row" },
      h("button", { type: "button", class: "btn primary small", onclick: () => commitVerdicts(g, true) }, "Done", h("kbd", null, "Enter")),
      h("button", { type: "button", class: "btn small", onclick: () => { pushUndo(); if (draft.snap[0]) draft.snap[0].more = !draft.snap[0].more; else draft.none_snap = true; draw(); } }, "Needs play", h("kbd", null, "N")),
      h("button", { type: "button", class: "btn small", onclick: () => { pushUndo(); if (draft.title[0]) draft.title[0].more = !draft.title[0].more; else draft.none_title = true; draw(); } }, "Needs title", h("kbd", null, "T")),
      h("button", { type: "button", class: "btn small", onclick: () => { pushUndo(); draft.title = []; draft.snap = []; draft.none_title = true; draft.none_snap = true; draw(); } }, "None fit", h("kbd", null, "B")),
      flagBtn(`Rotate ${g.rotate || 0}d`, g.rotate > 0, async () => { try { const next = ((g.rotate || 0) + 90) % 360; await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, rotate: next } }); load(); } catch (e) { toast(e.message, true); } }),
      flagBtn("Adult", g.adult, async () => { try { await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, adult: !g.adult } }); load(); } catch (e) { toast(e.message, true); } }),
      flagBtn("Complete <4", g.complete, async () => { try { await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, complete: { enabled: !g.complete, snaps: draft.snap.length, why: "single screen" } } }); load(); } catch (e) { toast(e.message, true); } }),
      h("button", { type: "button", class: "btn small", onclick: openReasonModal }, "Reason"),
      h("button", { type: "button", class: "btn small", disabled: !undoStack.length, onclick: () => { if (undoStack.length) { draft = JSON.parse(undoStack.pop()); draw(); } } }, "Undo"),
      h("span", { class: "spacer" }),
      h("a", { class: "btn small", href: `#/play/${g.system}/${g.sha1}` }, "Hand Play"),
      h("button", {
        type: "button", class: "btn small teal", onclick: async () => {
          try {
            const s = await api(`/api/share/${g.system}/${g.sha1}`, { method: "POST" });
            openModal("Share Submission (--share)", h("pre", { class: "code" }, s.text), [h("button", { type: "button", class: "btn primary", onclick: () => { navigator.clipboard.writeText(s.text); toast("Copied to clipboard."); } }, "Copy")]);
          } catch (e) { toast(e.message, true); }
        }
      }, "Share"),
    ) : h("div", { class: "card row" }, h("span", { class: "dim" }, "View-only mode: every non-GET request returns 405."));

    const headInfo = h("div", { class: "row", style: "margin-bottom:8px" },
      h("h2", { style: "font:600 21px var(--serif)" }, g.name),
      h("span", { class: "pill" }, g.system),
      h("span", { class: "pill " + (g.id_source === "unidentified" ? "bad" : g.id_source === "title-match" ? "amber" : "good") }, g.id_source),
      g.new_picks && h("span", { class: "pill plum" }, "New picks"),
      g.adult && h("span", { class: "pill bad" }, "Adult"),
      g.complete && h("span", { class: "pill teal" }, "Complete <4"),
      g.reason && h("span", { class: "pill warn" }, `${g.reason.code}: ${g.reason.why}`),
      h("span", { class: "mono faint", style: "font-size:11.5px;margin-left:auto" }, `sha1 ${shortSha(g.sha1)}`),
    );

    main.replaceChildren(
      top,
      h("div", { class: "tabs" }, ...listTabs),
      headInfo,
      h("div", { class: "buckets" },
        h("div", {
          class: "bucket",
          ondragover: (e) => { e.preventDefault(); e.currentTarget.classList.add("drag-over"); },
          ondragleave: (e) => e.currentTarget.classList.remove("drag-over"),
          ondrop: (e) => {
            e.preventDefault(); e.currentTarget.classList.remove("drag-over");
            const payload = JSON.parse(e.dataTransfer.getData("text/plain") || "{}");
            if (payload.take) moveToKind(payload.kind, payload.take, "title");
          },
        },
          h("div", { class: "bucket-lbl" }, h("span", null, "Title (1)"), h("b", null, draft.none_title ? "none" : "best")),
          draft.title.length ? makeTile("title", draft.title[0], 0) : h("div", { class: "empty", style: "padding:24px 8px" }, draft.none_title ? "Marked none" : "Drop title here"),
        ),
        h("div", {
          class: "bucket",
          ondragover: (e) => { e.preventDefault(); e.currentTarget.classList.add("drag-over"); },
          ondragleave: (e) => e.currentTarget.classList.remove("drag-over"),
          ondrop: (e) => {
            e.preventDefault(); e.currentTarget.classList.remove("drag-over");
            const payload = JSON.parse(e.dataTransfer.getData("text/plain") || "{}");
            if (payload.take) moveToKind(payload.kind, payload.take, "snap");
          },
        },
          h("div", { class: "bucket-lbl" }, h("span", null, `Gameplay (${draft.snap.length}/4)`), h("span", null, "drag or click controls")),
          draft.snap.length ? h("div", { class: "snap-grid" }, ...draft.snap.map((it, i) => makeTile("snap", it, i))) : h("div", { class: "empty", style: "padding:24px 8px" }, draft.none_snap ? "Marked none" : "Drop gameplay here"),
        ),
      ),
      acts,
      h("div", { class: "rej-box" },
        h("div", { class: "row" }, h("span", { class: "mono faint", style: "font-size:10.5px;text-transform:uppercase" }, `Other & Turned-Down Takes (${turnedDown.length})`), h("span", { class: "spacer" }), h("span", { class: "mono faint", style: "font-size:10.5px" }, "promote to keep or teach boot screen")),
        h("div", { class: "rej-grid" }, ...turnedDown.map((t) =>
          h("div", { class: "rej-tile" },
            h("img", { src: frameUrl(g, t.take), class: "px", loading: "lazy", alt: t.take, onclick: () => openLightbox([{ src: frameUrl(g, t.take), label: `${t.reason || t.kind} ${t.take}`, rotate: g.rotate }], 0) }),
            h("div", { class: "ft" },
              h("div", { class: "row", style: "justify-content:space-between" }, h("span", { style: t.reason ? "color:var(--bad)" : "color:var(--dim)" }, t.reason || t.kind), h("span", { class: "faint" }, t.frame != null ? `f:${t.frame}` : "")),
              h("div", { class: "row", style: "gap:4px" },
                h("button", { type: "button", class: "btn small", style: "padding:3px 5px;font-size:10.5px", title: "Inspect take facts", onclick: () => openTakeInspector(t.take) }, "i"),
                !PD.readOnly && h("button", { type: "button", class: "btn small", style: "flex:1;padding:3px 4px;font-size:10.5px", onclick: () => { pushUndo(); draft.bad = draft.bad.filter((b) => b.take !== t.take); draft.title = [{ take: t.take, more: false }]; draft.none_title = false; draw(); } }, "Title"),
                !PD.readOnly && h("button", { type: "button", class: "btn small", style: "flex:1;padding:3px 4px;font-size:10.5px", onclick: () => { pushUndo(); draft.bad = draft.bad.filter((b) => b.take !== t.take); draft.snap.push({ take: t.take, more: false }); if (draft.snap.length > 4) draft.snap.length = 4; draft.none_snap = false; draw(); } }, "Play"),
                !PD.readOnly && t.reason === "boot" && h("button", {
                  type: "button", class: "btn small amber", style: "padding:3px 4px;font-size:10.5px", onclick: async () => {
                    try { await api("/api/screens/teach", { method: "POST", json: { system: g.system, sha1: g.sha1, take: t.take } }); toast("Added screen to screens/" + g.system + ".tsv"); } catch (e) { toast(e.message, true); }
                  }
                }, "Teach"),
              ),
            ),
          )
        )),
      ),
      h("div", { class: "card row", style: "margin-top:12px;padding:9px 14px" },
        h("span", { class: "mono dim", style: "font-size:11.5px" }, replayData
          ? `verdicts replay: ${replayData.caught}/${replayData.bad_total} bad caught (${replayData.catch_rate != null ? replayData.catch_rate.toFixed(1) + "%" : "-"}), ${replayData.wrong} good turned down`
          : "verdicts replay checks how well the rules match your marks"),
        h("span", { class: "spacer" }),
        h("button", {
          type: "button", class: "btn small", onclick: async () => {
            try { replayData = await api("/api/verdicts/replay"); draw(); } catch (e) { toast(e.message, true); }
          }
        }, "Run Replay"),
      ),
    );
  }

  const onKey = (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.target.matches("input,textarea,select") || PD.lbState || !document.getElementById("modal").hidden) return;
    if (!data || !data.games.length) return;
    const g = data.games[idx];
    const k = e.key.toLowerCase();
    if (e.key === "ArrowRight") { idx = Math.min(data.games.length - 1, idx + 1); draft = initDraft(data.games[idx]); undoStack = []; draw(); }
    else if (e.key === "ArrowLeft") { idx = Math.max(0, idx - 1); draft = initDraft(data.games[idx]); undoStack = []; draw(); }
    else if (k === "g") { gridMode = !gridMode; draw(); }
    else if (k === "f") {
      const items = [
        ...draft.title.map((x) => ({ src: frameUrl(g, x.take), label: `Title ${x.take}`, rotate: g.rotate })),
        ...draft.snap.map((x, i) => ({ src: frameUrl(g, x.take), label: `Play #${i + 1} ${x.take}`, rotate: g.rotate })),
      ];
      if (items.length) openLightbox(items, 0);
    }
    else if (PD.readOnly) return;
    else if (e.key === "Enter") { e.preventDefault(); commitVerdicts(g, true); }
    else if (k === "b") { pushUndo(); draft.title = []; draft.snap = []; draft.none_title = true; draft.none_snap = true; draw(); }
    else if (k === "n") { pushUndo(); if (draft.snap[0]) draft.snap[0].more = !draft.snap[0].more; else draft.none_snap = true; draw(); }
    else if (k === "t") { pushUndo(); if (draft.title[0]) draft.title[0].more = !draft.title[0].more; else draft.none_title = true; draw(); }
    else if (k === "r") {
      const sel = h("select", null, ...(data.reason_codes || []).map((rc) => h("option", { value: rc.code, selected: g.reason && g.reason.code === rc.code }, `${rc.code}: ${rc.label}`)));
      const why = h("input", { class: "text", value: (g.reason && g.reason.why) || "", placeholder: "Short factual reason..." });
      openModal("Block Reason", h("div", { class: "wf-fields" }, h("label", { class: "field" }, "Code", sel), h("label", { class: "field" }, "Explanation", why)), [
        g.reason && h("button", { type: "button", class: "btn danger", onclick: async () => { try { await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, reason: null } }); closeModal(); load(); } catch (err) { toast(err.message, true); } } }, "Clear Reason"),
        h("button", { type: "button", class: "btn primary", onclick: async () => { try { await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, reason: { code: sel.value, why: why.value } } }); closeModal(); load(); } catch (err) { toast(err.message, true); } } }, "Save Reason"),
      ]);
    }
    else if (k === "a") { api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, adult: !g.adult } }).then(() => load()).catch((err) => toast(err.message, true)); }
    else if (k === "c") { api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, complete: { enabled: !g.complete, snaps: draft.snap.length, why: "single screen" } } }).then(() => load()).catch((err) => toast(err.message, true)); }
    else if (k === "w") { const next = ((g.rotate || 0) + 90) % 360; api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, rotate: next } }).then(() => load()).catch((err) => toast(err.message, true)); }
    else if (k === "u" && undoStack.length) { draft = JSON.parse(undoStack.pop()); draw(); }
  };
  document.addEventListener("keydown", onKey);
  PD.curCleanup = () => document.removeEventListener("keydown", onKey);
  await load();
};
