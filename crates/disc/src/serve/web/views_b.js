/* Views: Capture Queue/Scanner/Cost (#/capture) and Unified Review Workbench (#/review). */
"use strict";

PD.viewers.capture = async function (main, params) {
  const seq = PD.routeSeq;
  let alive = true;
  let renderSeq = 0;
  const active = () => alive && PD.routeSeq === seq;
  PD.curCleanup = () => { alive = false; };

  let tab = params.get("tab") || "queue";
  let scanSys = params.get("system") || "";
  let scanState = "all";
  let scanQ = params.get("q") || "";
  let scanOffset = 0;
  const scanLimit = 200;

  async function render() {
    const myRender = ++renderSeq;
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
      if (!active() || myRender !== renderSeq) return;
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
                const paceVal = paceIn.value === "" ? 1.0 : Number(paceIn.value);
                await api("/api/jobs/batch", { method: "POST", json: { system: sysSel.value || undefined, jobs: Number(jobsIn.value) || 4, pace: paceVal, by_game: true } });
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
        if (!active()) return;
        if (!PD.jobs.length) {
          mount(listEl, h("div", { class: "card empty" }, h("h2", null, "No jobs yet"), h("p", null, "Launch a scan, batch, search, build, or sync job to watch live output here.")));
          return;
        }
        mount(listEl, ...PD.jobs.map((j) => {
          const pct = j.total > 0 ? Math.round((j.done / j.total) * 100) : (j.state === "done" ? 100 : 0);
          const badgeCls = j.state === "done" ? "good" : j.state === "failed" ? "bad" : (j.state === "paused" || j.state === "queued") ? "warn" : "plum";
          const barW = j.total ? pct : (j.state === "running" ? 45 : j.state === "queued" ? 10 : pct);
          const hasLogs = Boolean(j.logs && j.logs.length);
          return h("div", { class: "card" },
            h("div", { class: "row" },
              h("b", { style: "font-family:var(--serif);font-size:15px" }, j.label),
              h("span", { class: `pill ${badgeCls}` }, j.state),
              h("span", { class: "mono dim", id: `cnt-${j.id}`, style: "font-size:11.5px", hidden: !(j.total > 0) }, j.total > 0 ? `${j.done} / ${j.total} (${pct}%)` : ""),
              h("span", { class: "spacer" }),
              !PD.readOnly && j.state === "running" && h("button", { type: "button", class: "btn small", onclick: () => api(`/api/jobs/${j.id}/pause`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "Pause"),
              !PD.readOnly && j.state === "paused" && h("button", { type: "button", class: "btn small", onclick: () => api(`/api/jobs/${j.id}/resume`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "Resume"),
              !PD.readOnly && (j.state === "running" || j.state === "paused" || j.state === "queued") && h("button", { type: "button", class: "btn small danger", onclick: () => api(`/api/jobs/${j.id}/cancel`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "Cancel"),
            ),
            h("div", { class: "bar " + (j.state === "done" ? "good" : (j.state === "paused" || j.state === "queued") ? "warn" : "") }, h("i", { id: `bar-${j.id}`, style: `width:${barW}%` })),
            h("p", { class: "mono faint", id: `cur-${j.id}`, style: "font-size:11.5px;margin-top:6px", hidden: !j.current }, j.current || ""),
            h("pre", { class: "log-box", id: `log-${j.id}`, style: "margin-top:8px", hidden: !hasLogs }, hasLogs ? j.logs.slice(-18).join("\n") : ""),
          );
        }));
      };
      drawJobs();
      window.onPDJobs = drawJobs;
      window.onPDJobLog = (d) => {
        if (!active()) return;
        const job = PD.jobs.find((j) => j.id === d.id);
        if (!job) return;
        const box = document.getElementById(`log-${d.id}`);
        if (box) {
          box.hidden = false;
          box.textContent = (job.logs || []).slice(-18).join("\n");
          box.scrollTop = box.scrollHeight;
        }
        const cur = document.getElementById(`cur-${d.id}`);
        if (cur && d.current) {
          cur.hidden = false;
          cur.textContent = d.current;
        }
        const cnt = document.getElementById(`cnt-${d.id}`);
        const bar = document.getElementById(`bar-${d.id}`);
        if (d.total > 0) {
          const pct = Math.round((d.done / d.total) * 100);
          if (cnt) { cnt.hidden = false; cnt.textContent = `${d.done} / ${d.total} (${pct}%)`; }
          if (bar) { bar.style.width = `${pct}%`; }
        }
      };
      mount(main, header, launcher, listEl);
    } else if (tab === "scan") {
      window.onPDJobs = null;
      window.onPDJobLog = null;
      const qs = new URLSearchParams({ system: scanSys, state: scanState, q: scanQ, limit: String(scanLimit), offset: String(scanOffset) });
      const data = await api(`/api/scan?${qs}`);
      if (!active() || myRender !== renderSeq) return;
      const qIn = h("input", { class: "text", type: "search", placeholder: "Filter filename or SHA-1...", value: scanQ });
      const sysSel = h("select", null,
        h("option", { value: "" }, "All systems"),
        ...PD.systems.map((s) => h("option", { value: s.id, selected: s.id === scanSys }, s.name))
      );
      sysSel.addEventListener("change", () => { scanSys = sysSel.value; scanOffset = 0; render(); });
      qIn.addEventListener("keydown", (e) => { if (e.key === "Enter") { scanQ = qIn.value; scanOffset = 0; render(); } });
      const chips = ["all", "captured", "missing", "retry", "waiting", "excluded"].map((st) =>
        h("button", { type: "button", class: "tab" + (scanState === st ? " on" : ""), onclick: () => { scanState = st; scanOffset = 0; render(); } },
          st, h("b", null, fmt((data.counts || {})[st] || 0)))
      );
      const rows = (data.rows || []).map((r) => h("tr", null,
        h("td", null, h("b", null, r.name)),
        h("td", { class: "mono" }, r.system),
        h("td", { class: "mono faint" }, shortSha(r.sha1)),
        h("td", null, h("span", { class: "pill " + (r.list === "unidentified" ? "bad" : r.list === "title-match" ? "warn" : "good") }, r.list)),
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
      const total = data.total || 0;
      const shownFrom = total ? scanOffset + 1 : 0;
      const shownTo = Math.min(total, scanOffset + (data.rows || []).length);
      const pager = total > scanLimit ? h("div", { class: "card row", style: "margin-top:10px;padding:8px 14px" },
        h("span", { class: "mono dim", style: "font-size:11.5px" }, `Showing ${fmt(shownFrom)}-${fmt(shownTo)} of ${fmt(total)}`),
        h("span", { class: "spacer" }),
        h("button", { type: "button", class: "btn small", disabled: scanOffset === 0, onclick: () => { scanOffset = Math.max(0, scanOffset - scanLimit); render(); } }, "Prev Page"),
        h("button", { type: "button", class: "btn small", disabled: scanOffset + scanLimit >= total, onclick: () => { scanOffset += scanLimit; render(); } }, "Next Page"),
      ) : null;
      mount(main, header,
        h("div", { class: "row", style: "margin-bottom:10px" },
          sysSel, qIn,
          h("button", { type: "button", class: "btn small", onclick: () => { scanQ = qIn.value; scanOffset = 0; render(); } }, "Filter"),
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
        pager,
      );
    } else {
      window.onPDJobs = null;
      window.onPDJobLog = null;
      const c = await api("/api/cost");
      if (!active() || myRender !== renderSeq) return;
      const maxCpu = Math.max(...(c.systems || []).map((s) => s.avg_cpu_s || 0), 1);
      mount(main, header,
        h("div", { class: "kpis" },
          h("div", { class: "kpi" }, h("div", { class: "lbl" }, "Total CPU"), h("div", { class: "val" }, `${(c.cpu_seconds / 3600).toFixed(1)}h`), h("div", { class: "sub" }, `${fmt(c.total_runs)} attempts`)),
          h("div", { class: "kpi plum" }, h("div", { class: "lbl" }, "Avg / Dump"), h("div", { class: "val" }, `${c.avg_cpu_seconds.toFixed(1)}s`), h("div", { class: "sub" }, "runs.tsv log")),
          h("div", { class: "kpi good" }, h("div", { class: "lbl" }, "Success Rate"), h("div", { class: "val" }, `${c.success_rate.toFixed(1)}%`), h("div", { class: "sub" }, `${fmt(c.failed)} failed`)),
          h("div", { class: "kpi" }, h("div", { class: "lbl" }, "Peak RSS"), h("div", { class: "val" }, `${Math.round(c.peak_mb)} MB`), h("div", { class: "sub" }, "highest worker")),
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
  const seq = PD.routeSeq;
  let alive = true;
  const active = () => alive && PD.routeSeq === seq;

  const target = targetArg || (PD.overview && PD.overview.systems && PD.overview.systems[0] ? PD.overview.systems[0].id : (PD.systems[0] ? PD.systems[0].id : "nes"));
  let list = params.get("list") || "unchecked";
  let set = params.get("set") || "";
  let only = params.get("only") || "";
  let offset = 0;
  const pageLimit = 400;
  let removedKeys = new Set();
  let gridMode = false;
  let data = null;
  let idx = 0;
  let replayData = null;
  let draft = null;
  let undoStack = [];
  let saving = false;
  let loadSeq = 0;
  let activeDrag = null;
  let rejScrollLeft = 0;
  let lastGameKey = "";
  let curFitFn = null;
  let resizeRaf = 0;
  const scheduleFit = () => {
    if (!curFitFn || resizeRaf) return;
    resizeRaf = requestAnimationFrame(() => {
      resizeRaf = 0;
      if (active() && curFitFn) curFitFn();
    });
  };
  const onWinResize = () => scheduleFit();
  const resizeObs = typeof ResizeObserver !== "undefined" ? new ResizeObserver(scheduleFit) : null;
  if (resizeObs) resizeObs.observe(main);
  window.addEventListener("resize", onWinResize);

  function matchesCurrentList(g) {
    if (list === "unchecked") return g.status === "unchecked";
    if (list === "new") return Boolean(g.new_picks);
    if (list === "pending") return g.status === "pending";
    if (list === "blocked") return g.status === "blocked";
    if (list === "finished") return g.status === "finished";
    if (list === "unreleased") return g.status === "finished" && (!g.release_state || g.release_state === "none");
    if (list === "staged") return g.release_state === "staged";
    if (list === "released") return g.release_state === "released";
    if (list === "adult") return Boolean(g.adult);
    return true;
  }

  function syncRemoved(g) {
    const k = `${g.system}:${g.sha1}`;
    if (matchesCurrentList(g)) removedKeys.delete(k);
    else removedKeys.add(k);
  }

  function applyCountDelta(prevStatus, nextStatus, prevNew, nextNew, releaseState) {
    if (!data || !data.counts) return;
    if (prevStatus && prevStatus !== nextStatus) {
      data.counts[prevStatus] = Math.max(0, (data.counts[prevStatus] || 0) - 1);
      data.counts[nextStatus] = (data.counts[nextStatus] || 0) + 1;
      if (!releaseState || releaseState === "none") {
        if (prevStatus === "finished") data.counts.unreleased = Math.max(0, (data.counts.unreleased || 0) - 1);
        if (nextStatus === "finished") data.counts.unreleased = (data.counts.unreleased || 0) + 1;
      }
    }
    if (Boolean(prevNew) !== Boolean(nextNew)) {
      data.counts.new = Math.max(0, (data.counts.new || 0) + (nextNew ? 1 : -1));
    }
  }

  function nextPageOffset() {
    return Math.max(0, offset + ((data && data.games.length) || 0) - removedKeys.size);
  }

  function applyServerState(g, res) {
    const prevStatus = g.status;
    const prevNew = g.new_picks;
    if (res && Array.isArray(res.marks)) g.marks = res.marks;
    if (res && Array.isArray(res.title_picks)) g.title_picks = res.title_picks;
    if (res && Array.isArray(res.play_picks)) g.play_picks = res.play_picks;
    if (res && typeof res.need_title === "boolean") g.need_title = res.need_title;
    if (res && typeof res.need_play === "boolean") g.need_play = res.need_play;
    if (res && typeof res.status === "string") g.status = res.status;
    if (res && typeof res.new_picks === "boolean") g.new_picks = res.new_picks;
    applyCountDelta(prevStatus, g.status, prevNew, g.new_picks, g.release_state);
    syncRemoved(g);
  }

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

  function goTo(newIdx) {
    if (!data || !data.games.length) return;
    idx = Math.max(0, Math.min(data.games.length - 1, newIdx));
    draft = initDraft(data.games[idx]);
    undoStack = [];
    draw();
  }

  async function load(keepIdx) {
    const myLoad = ++loadSeq;
    const fetchPage = async () => {
      const qs = new URLSearchParams({ list, limit: String(pageLimit), offset: String(offset) });
      if (set) qs.set("set", set);
      if (only) qs.set("only", only);
      return api(`/api/review/${encodeURIComponent(target)}?${qs}`);
    };
    const res = await fetchPage();
    if (!active() || myLoad !== loadSeq) return;
    data = res;
    if (!data.games.length && offset > 0 && (data.total || 0) > 0) {
      offset = Math.max(0, Math.floor((data.total - 1) / pageLimit) * pageLimit);
      const retry = await fetchPage();
      if (!active() || myLoad !== loadSeq) return;
      data = retry;
    }
    removedKeys = new Set();
    if (!keepIdx || idx >= data.games.length) idx = Math.max(0, Math.min(idx, data.games.length - 1));
    draft = initDraft(data.games[idx]);
    undoStack = [];
    draw();
  }

  async function commitVerdicts(g, nextAfter) {
    if (saving) return;
    saving = true;
    draw();
    try {
      const res = await api("/api/verdicts", {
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
      applyServerState(g, res);
      toast(`Saved verdicts for ${g.name}.`);
      if (!active()) return;
      const hasMoreAfterPage = offset + data.games.length < (data.total || 0);
      if (nextAfter && idx + 1 < data.games.length) {
        goTo(idx + 1);
      } else if (nextAfter && hasMoreAfterPage) {
        offset = nextPageOffset();
        idx = 0;
        await load(false);
      } else {
        await load(true);
      }
    } catch (e) {
      toast(e.message, true);
    } finally {
      saving = false;
      if (active()) draw();
    }
  }

  function frameUrl(g, take) {
    return `/frames/${g.system}/${g.sha1}/${take}.png`;
  }

  function openReasonModal(g) {
    const sel = h("select", null, ...(data.reason_codes || []).map((rc) => h("option", { value: rc.code, selected: g.reason && g.reason.code === rc.code }, `${rc.code}: ${rc.label}`)));
    const why = h("input", { class: "text", value: (g.reason && g.reason.why) || "", placeholder: "Short factual reason..." });
    openModal("Block Reason", h("div", { class: "wf-fields" }, h("label", { class: "field" }, "Code", sel), h("label", { class: "field" }, "Explanation", why)), [
      g.reason && h("button", {
        type: "button", class: "btn danger", onclick: async () => {
          try {
            const res = await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, reason: null } });
            g.reason = null;
            applyServerState(g, res);
            if (!active()) return;
            closeModal();
            draw();
          } catch (e) { toast(e.message, true); }
        }
      }, "Clear Reason"),
      h("button", {
        type: "button", class: "btn primary", onclick: async () => {
          try {
            const res = await api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, reason: { code: sel.value, why: why.value } } });
            const lbl = (data.reason_codes || []).find((rc) => rc.code === sel.value);
            g.reason = { code: sel.value, label: lbl ? lbl.label : sel.value, why: why.value };
            applyServerState(g, res);
            if (!active()) return;
            closeModal();
            draw();
          } catch (e) { toast(e.message, true); }
        }
      }, "Save Reason"),
    ]);
  }

  function toggleRotate(g) {
    const next = ((g.rotate || 0) + 90) % 360;
    api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, rotate: next } })
      .then(() => { g.rotate = next; if (active()) draw(); })
      .catch((e) => toast(e.message, true));
  }

  function toggleAdult(g) {
    const next = !g.adult;
    api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, adult: next } })
      .then((res) => {
        g.adult = next;
        if (data.counts) data.counts.adult = Math.max(0, (data.counts.adult || 0) + (next ? 1 : -1));
        applyServerState(g, res);
        if (active()) draw();
      })
      .catch((e) => toast(e.message, true));
  }

  function toggleComplete(g) {
    const next = !g.complete;
    api("/api/flags", { method: "POST", json: { system: g.system, sha1: g.sha1, complete: { enabled: next, snaps: draft.snap.length, why: "single screen" } } })
      .then((res) => {
        g.complete = next;
        applyServerState(g, res);
        if (active()) draw();
      })
      .catch((e) => toast(e.message, true));
  }

  function draw() {
    if (!active() || !data) return;
    const sysSel = h("select", { onchange: (e) => { location.hash = `#/review/${e.target.value}`; } },
      h("option", { value: "adult", selected: target === "adult" }, "Adult-tagged"),
      ...PD.systems.map((s) => h("option", { value: s.id, selected: s.id === target }, `${s.name} (${s.id})`)),
    );
    const mastersCfg = Boolean(PD.overview && PD.overview.masters && PD.overview.masters.configured);
    const listKeys = ["unchecked", "pending", "blocked", "finished"];
    if (mastersCfg || list === "unreleased" || list === "staged" || list === "released") {
      listKeys.push("unreleased", "staged", "released");
    }
    if (((data.counts || {}).new || 0) > 0 || list === "new") {
      listKeys.push("new");
    }
    listKeys.push("adult", "all");
    const listLabels = {
      unchecked: "In Work",
      pending: "Needs Play",
      blocked: "Blocked",
      finished: "Finished",
      unreleased: "Ready",
      staged: "Staged",
      released: "Released",
      new: "New picks",
      adult: "Adult",
      all: "All",
    };
    const listTabs = listKeys.map((k) =>
      h("button", { type: "button", class: "tab" + (list === k ? " on" : ""), onclick: () => { list = k; idx = 0; offset = 0; load(false); } },
        listLabels[k] || k,
        h("b", null, fmt((data.counts || {})[k] || 0)))
    );

    const total = data.total || 0;
    const globalIdx = total ? offset + idx + 1 : 0;
    const top = h("div", { class: "page-head" },
      h("div", { class: "row" },
        h("h1", null, set ? `Set: ${set}` : target === "adult" ? "Adult Games" : "Review Workbench"),
        sysSel,
      ),
      h("div", { class: "row" },
        h("button", { type: "button", class: "btn small", disabled: saving || (idx === 0 && offset === 0), onclick: async () => {
          if (idx > 0) goTo(idx - 1);
          else if (offset > 0) {
            const prev = Math.max(0, offset - pageLimit);
            idx = offset - prev - 1;
            offset = prev;
            await load(true);
          }
        } }, "Prev"),
        h("span", { class: "mono dim", style: "font-size:12px" }, total ? `${globalIdx} / ${fmt(total)}` : "0 / 0"),
        h("button", { type: "button", class: "btn small", disabled: saving || offset + idx + 1 >= total, onclick: async () => {
          if (idx + 1 < data.games.length) goTo(idx + 1);
          else if (offset + data.games.length < total) { offset = nextPageOffset(); idx = 0; await load(false); }
        } }, "Next"),
        h("button", { type: "button", class: "btn small" + (gridMode ? " primary" : ""), onclick: () => { gridMode = !gridMode; draw(); } }, gridMode ? "Bucket View" : "Grid"),
      ),
    );

    if (!data.games.length) {
      mount(main, top, h("div", { class: "tabs" }, ...listTabs), h("div", { class: "card empty" }, h("h2", null, "Nothing in this list"), h("p", null, "Switch lists above or run a capture batch.")));
      return;
    }

    const pagerBar = total > pageLimit ? h("div", { class: "card row", style: "margin-top:10px;padding:8px 14px" },
      h("span", { class: "mono dim", style: "font-size:11.5px" }, `Showing ${fmt(offset + 1)}-${fmt(offset + data.games.length)} of ${fmt(total)} games`),
      h("span", { class: "spacer" }),
      h("button", { type: "button", class: "btn small", disabled: saving || offset === 0, onclick: () => { offset = Math.max(0, offset - pageLimit); idx = 0; load(false); } }, "Prev Page"),
      h("button", { type: "button", class: "btn small", disabled: saving || offset + data.games.length >= total, onclick: () => { offset = nextPageOffset(); idx = 0; load(false); } }, "Next Page"),
    ) : null;

    if (gridMode) {
      curFitFn = null;
      const sgPairs = [];
      const cards = data.games.map((g, i) => {
        const makeSlot = (take) => {
          const slot = h("div", { class: "sg-slot" });
          if (take) {
            const img = h("img", { src: frameUrl(g, take), class: "px", loading: "lazy", alt: "" });
            const fitIt = () => PD.fitImg(img, slot.clientWidth, slot.clientHeight, g.rotate || 0, g.av && g.av.width, g.av && g.av.height);
            img.addEventListener("load", fitIt);
            slot.appendChild(img);
            sgPairs.push(fitIt);
          }
          return slot;
        };
        return h("div", { class: "sg-card", onclick: () => { gridMode = false; goTo(i); } },
          h("div", { class: "sg-pair" }, makeSlot(g.title_picks[0]), makeSlot(g.play_picks[0])),
          h("div", { class: "sg-meta" },
            h("b", null, g.name),
            h("span", { class: "pill " + (g.status === "finished" ? "good" : g.status === "pending" ? "warn" : "") }, `${g.title_picks.length}+${g.play_picks.length}`),
          ),
        );
      });
      top.classList.add("rv-head");
      mount(main, top, h("div", { class: "tabs rv-tabs" }, ...listTabs), h("div", { class: "sheet-grid" }, ...cards), pagerBar);
      curFitFn = () => { sgPairs.forEach((fn) => fn()); };
      scheduleFit();
      return;
    }

    const g = data.games[idx];
    const gameKey = `${g.system}:${g.sha1}`;
    const prevStrip = main.querySelector(".rej-strip");
    if (gameKey !== lastGameKey) {
      lastGameKey = gameKey;
      rejScrollLeft = 0;
    } else if (prevStrip) {
      rejScrollLeft = prevStrip.scrollLeft;
    }

    const takeMap = new Map();
    for (const t of [...g.takes, ...g.contributed, ...g.rejects]) {
      if (!takeMap.has(t.take)) takeMap.set(t.take, t);
    }
    const allKnown = [...takeMap.values()];
    const findTake = (tid) => takeMap.get(tid);

    const inDraft = new Set([...draft.title.map((x) => x.take), ...draft.snap.map((x) => x.take)]);
    const turnedDown = allKnown.filter((t) => !inDraft.has(t.take));

    const lbItems = [
      ...draft.title.map((x) => ({ src: frameUrl(g, x.take), label: `Title ${x.take}`, rotate: g.rotate })),
      ...draft.snap.map((x, i) => ({ src: frameUrl(g, x.take), label: `Play #${i + 1} ${x.take}`, rotate: g.rotate })),
      ...turnedDown.map((t) => ({ src: frameUrl(g, t.take), label: `${t.reason || t.kind} ${t.take}`, rotate: g.rotate })),
    ];

    const clearBad = (take, kind) => {
      draft.bad = draft.bad.filter((b) => !(b.take === take && (!kind || b.kind === kind)));
    };
    const addBad = (kind, take) => {
      if (!draft.bad.some((b) => b.kind === kind && b.take === take)) {
        draft.bad.push({ kind, take, reason: "" });
      }
    };
    const clearDragUI = () => {
      activeDrag = null;
      main.querySelectorAll(".drag-over").forEach((el) => el.classList.remove("drag-over"));
      main.querySelectorAll(".is-dragging").forEach((el) => el.classList.remove("is-dragging"));
    };
    const readDrag = (e) => {
      if (activeDrag && activeDrag.take) return activeDrag;
      try {
        const parsed = JSON.parse(e.dataTransfer.getData("text/plain") || "{}");
        return parsed && parsed.take ? parsed : null;
      } catch (_) {
        return null;
      }
    };
    const bindDragSource = (el, kind, index, take) => {
      if (PD.readOnly) return;
      el.setAttribute("draggable", "true");
      el.addEventListener("dragstart", (e) => {
        if (e.target.closest("button")) { e.preventDefault(); return; }
        activeDrag = { kind, index, take };
        el.classList.add("is-dragging");
        try {
          e.dataTransfer.effectAllowed = "move";
          e.dataTransfer.setData("text/plain", JSON.stringify(activeDrag));
        } catch (_) {}
      });
      el.addEventListener("dragend", clearDragUI);
    };
    const attachDropHandlers = (el, toKind, toIdx) => {
      if (PD.readOnly) return;
      el.addEventListener("dragover", (e) => {
        e.preventDefault();
        e.stopPropagation();
        el.classList.add("drag-over");
      });
      el.addEventListener("dragleave", (e) => {
        if (!el.contains(e.relatedTarget)) el.classList.remove("drag-over");
      });
      el.addEventListener("drop", (e) => {
        e.preventDefault();
        e.stopPropagation();
        el.classList.remove("drag-over");
        const from = readDrag(e);
        clearDragUI();
        if (from && from.take) dropOnSlot(from, toKind, toIdx);
      });
    };

    const dropOnSlot = (from, toKind, toIdx) => {
      if (!from || !from.take) return;
      const fKind = from.kind || "pool";
      const tid = from.take;
      const findSnapIdx = () => (
        typeof from.index === "number" && from.index >= 0 && draft.snap[from.index] && draft.snap[from.index].take === tid
          ? from.index
          : draft.snap.findIndex((x) => x.take === tid)
      );

      if (toKind === "pool") {
        if (fKind !== "title" && fKind !== "snap") return;
        pushUndo();
        if (fKind === "title") draft.title = draft.title.filter((x) => x.take !== tid);
        else draft.snap = draft.snap.filter((x) => x.take !== tid);
        addBad(fKind, tid);
        draw();
        return;
      }

      if (fKind === "pool") {
        if (toKind === "title") {
          pushUndo();
          draft.none_title = false;
          clearBad(tid, "title");
          draft.snap = draft.snap.filter((x) => x.take !== tid);
          draft.title = [{ take: tid, more: false }];
          draw();
          return;
        }
        if (toKind === "snap") {
          if (toIdx >= 0 && toIdx < draft.snap.length) {
            pushUndo();
            draft.none_snap = false;
            clearBad(tid, "snap");
            draft.snap[toIdx] = { take: tid, more: false };
            draw();
            return;
          }
          if (draft.snap.length >= 4) {
            toast("Drop directly on a gameplay slot to swap it.", true);
            return;
          }
          pushUndo();
          draft.none_snap = false;
          clearBad(tid, "snap");
          if (!draft.snap.some((x) => x.take === tid)) draft.snap.push({ take: tid, more: false });
          draw();
          return;
        }
      }

      if (fKind === "snap" && toKind === "snap") {
        const si = findSnapIdx();
        if (si < 0 || si === toIdx) return;
        pushUndo();
        const more0 = Boolean(draft.snap[0] && draft.snap[0].more);
        if (toIdx >= 0 && toIdx < draft.snap.length) {
          const tmp = draft.snap[si];
          draft.snap[si] = draft.snap[toIdx];
          draft.snap[toIdx] = tmp;
        } else {
          const [moved] = draft.snap.splice(si, 1);
          draft.snap.push(moved);
        }
        draft.snap.forEach((x, k) => { x.more = k === 0 ? more0 : false; });
        draw();
        return;
      }

      if (fKind === "snap" && toKind === "title") {
        const si = findSnapIdx();
        if (si < 0) return;
        pushUndo();
        draft.none_title = false;
        const prevSnap = draft.snap[si];
        clearBad(prevSnap.take, "title");
        if (draft.title.length > 0) {
          const prevTitle = draft.title[0];
          clearBad(prevTitle.take, "snap");
          draft.title = [{ take: prevSnap.take, more: false }];
          draft.snap[si] = { take: prevTitle.take, more: si === 0 && Boolean(prevSnap.more) };
        } else {
          draft.snap.splice(si, 1);
          draft.title = [{ take: prevSnap.take, more: false }];
          if (si === 0 && draft.snap.length > 0 && prevSnap.more) draft.snap[0].more = true;
        }
        draw();
        return;
      }

      if (fKind === "title" && toKind === "snap") {
        if (!draft.title.length) return;
        const prevTitle = draft.title[0];
        if (toIdx >= 0 && toIdx < draft.snap.length) {
          pushUndo();
          draft.none_snap = false;
          const prevSnap = draft.snap[toIdx];
          clearBad(prevTitle.take, "snap");
          clearBad(prevSnap.take, "title");
          draft.snap[toIdx] = { take: prevTitle.take, more: toIdx === 0 && Boolean(prevSnap.more) };
          draft.title = [{ take: prevSnap.take, more: false }];
          draw();
          return;
        }
        if (draft.snap.length >= 4) {
          toast("Drop directly on a gameplay slot to swap it.", true);
          return;
        }
        pushUndo();
        draft.none_snap = false;
        clearBad(prevTitle.take, "snap");
        draft.snap.push({ take: prevTitle.take, more: false });
        draft.title = [];
        draw();
      }
    };

    const openTakeInspector = async (tid) => {
      try {
        const detail = await api(`/api/review/${encodeURIComponent(g.system)}/${encodeURIComponent(g.sha1)}`);
        if (!active()) return;
        const rep = detail.report || {};
        const match = [...(rep.takes || []), ...(rep.rejects || []), ...(rep.contributed || [])].find((t) => t.take === tid);
        const lbIdx = lbItems.findIndex((it) => it.src === frameUrl(g, tid));
        const img = h("img", { src: frameUrl(g, tid), class: "px", alt: tid });
        const box = h("div", {
          class: "inspector-media",
          title: "Open full screen",
          onclick: () => openLightbox(lbIdx >= 0 ? lbItems : [{ src: frameUrl(g, tid), label: tid, rotate: g.rotate }], Math.max(0, lbIdx)),
        }, img);
        const fitInsp = () => PD.fitImg(img, box.clientWidth, box.clientHeight, g.rotate || 0, g.av && g.av.width, g.av && g.av.height);
        img.addEventListener("load", fitInsp);
        const body = h("div", { class: "wf-fields" },
          box,
          h("div", { class: "row mono dim", style: "font-size:11.5px;gap:14px" },
            h("span", null, `take: ${tid}`),
            h("span", null, `frame: ${match && match.frame != null ? match.frame : "?"}`),
            h("span", null, `kind: ${match ? match.kind : "?"}`),
            h("span", null, `line: ${match && match.line ? match.line : "-"}`),
            h("span", null, `score: ${match && match.score != null ? match.score : "-"}`),
            match && match.reason ? h("span", { style: "color:var(--bad)" }, `reason: ${match.reason}`) : null,
          ),
          h("pre", { class: "code", style: "max-height:220px" }, JSON.stringify(match || { take: tid }, null, 2)),
        );
        openModal(`Take Inspector: ${tid}`, body, null, true);
        requestAnimationFrame(fitInsp);
      } catch (e) { toast(e.message, true); }
    };

    const makeTile = (kind, item, i) => {
      const info = findTake(item.take) || {};
      const img = h("img", {
        src: frameUrl(g, item.take),
        class: "px",
        alt: item.take,
        draggable: "false",
        onload: scheduleFit,
        onclick: () => openLightbox(lbItems, kind === "title" ? i : draft.title.length + i),
      });
      const tile = h("div", { class: "frame-tile" + (i === 0 ? " best" : ""), "data-slot-kind": kind, "data-slot-idx": String(i) },
        h("div", { class: "frame-media" },
          h("div", { class: "frame-ctrls" },
            h("button", { type: "button", class: "fc-btn", title: "Inspect take facts", onclick: () => openTakeInspector(item.take) }, "i"),
            !PD.readOnly && kind === "snap" && i > 0 && h("button", {
              type: "button", class: "fc-btn", title: "Promote", onclick: () => {
                pushUndo();
                const more0 = Boolean(draft.snap[0] && draft.snap[0].more);
                const [x] = draft.snap.splice(i, 1);
                draft.snap.splice(i - 1, 0, x);
                draft.snap.forEach((it, k) => { it.more = k === 0 ? more0 : false; });
                draw();
              }
            }, "^"),
            !PD.readOnly && h("button", {
              type: "button",
              class: "fc-btn",
              title: kind === "title" ? (draft.snap.length >= 4 ? "Swap with gameplay #1" : "Move to gameplay") : "Swap with title",
              onclick: () => kind === "title"
                ? dropOnSlot({ kind: "title", index: 0, take: item.take }, "snap", draft.snap.length >= 4 ? 0 : -1)
                : dropOnSlot({ kind: "snap", index: i, take: item.take }, "title", 0),
            }, kind === "title" ? "P" : "T"),
            !PD.readOnly && h("button", { type: "button", class: "fc-btn", title: "Turn down", onclick: () => dropOnSlot({ kind, index: i, take: item.take }, "pool", -1) }, "x"),
          ),
          img,
        ),
        h("div", { class: "frame-cap" }, h("b", null, i === 0 ? (item.more ? "best*" : "best") : `@${i + 1}`), h("span", null, info.frame != null ? `f:${info.frame}` : shortSha(item.take))),
      );
      bindDragSource(tile, kind, i, item.take);
      attachDropHandlers(tile, kind, i);
      return tile;
    };

    const makeEmptySlot = (kind, i, text) => {
      const el = h("div", { class: "slot-empty", "data-slot-kind": kind, "data-slot-idx": String(i) }, text);
      attachDropHandlers(el, kind, i);
      return el;
    };

    const flagBtn = (label, activeFlag, fn) => h("button", { type: "button", class: "btn small" + (activeFlag ? " primary" : ""), onclick: fn }, label);

    const acts = !PD.readOnly ? h("div", { class: "card row rv-acts" },
      h("button", { type: "button", class: "btn primary small", disabled: saving, onclick: () => commitVerdicts(g, true) }, saving ? "Saving..." : "Done", h("kbd", null, "Enter")),
      h("button", { type: "button", class: "btn small", onclick: () => { pushUndo(); if (draft.snap[0]) draft.snap[0].more = !draft.snap[0].more; else draft.none_snap = true; draw(); } }, "Needs play", h("kbd", null, "N")),
      h("button", { type: "button", class: "btn small", onclick: () => { pushUndo(); if (draft.title[0]) draft.title[0].more = !draft.title[0].more; else draft.none_title = true; draw(); } }, "Needs title", h("kbd", null, "T")),
      h("button", { type: "button", class: "btn small", onclick: () => { pushUndo(); draft.title = []; draft.snap = []; draft.none_title = true; draft.none_snap = true; draw(); } }, "None fit", h("kbd", null, "B")),
      flagBtn(`Rotate ${g.rotate || 0}d`, g.rotate > 0, () => toggleRotate(g)),
      flagBtn("Adult", g.adult, () => toggleAdult(g)),
      flagBtn("Complete <4", g.complete, () => toggleComplete(g)),
      h("button", { type: "button", class: "btn small", onclick: () => openReasonModal(g) }, "Reason"),
      h("button", { type: "button", class: "btn small", disabled: !undoStack.length, onclick: () => { if (undoStack.length) { draft = JSON.parse(undoStack.pop()); draw(); } } }, "Undo"),
      h("span", { class: "spacer" }),
      h("a", { class: "btn small", href: `#/play/${g.system}/${g.sha1}` }, "Hand Play"),
      h("button", {
        type: "button", class: "btn small teal", onclick: async () => {
          try {
            const s = await api(`/api/share/${g.system}/${g.sha1}`, { method: "POST" });
            if (!active()) return;
            openModal("Share Submission (--share)", h("pre", { class: "code" }, s.text), [h("button", { type: "button", class: "btn primary", onclick: () => { navigator.clipboard.writeText(s.text); toast("Copied to clipboard."); } }, "Copy")]);
          } catch (e) { toast(e.message, true); }
        }
      }, "Share"),
    ) : h("div", { class: "card row rv-acts" }, h("span", { class: "dim" }, "View-only mode: every non-GET request returns 405."));

    const headInfo = h("div", { class: "row rv-gamehead" },
      h("h2", null, g.name),
      h("span", { class: "pill" }, g.system),
      h("span", { class: "pill " + (g.id_source === "unidentified" ? "bad" : g.id_source === "title-match" ? "warn" : "good") }, g.id_source),
      g.release_state === "released" && h("span", { class: "pill teal" }, g.release_tag ? `RELEASED (${g.release_tag})` : "RELEASED"),
      g.release_state === "staged" && h("span", { class: "pill teal" }, "STAGED"),
      g.new_picks && h("span", { class: "pill plum" }, "New picks"),
      g.adult && h("span", { class: "pill bad" }, "Adult"),
      g.complete && h("span", { class: "pill good" }, "Complete <4"),
      g.reason && h("span", { class: "pill warn" }, `${g.reason.code}: ${g.reason.why}`),
      h("span", { class: "mono faint", style: "font-size:11px;margin-left:auto" }, `sha1 ${shortSha(g.sha1)}`),
    );

    const titleBucket = h("div", { class: "bucket bucket-title" },
      h("div", { class: "bucket-lbl" }, h("span", null, "Title (1)"), h("b", null, draft.none_title ? "none" : "best")),
      h("div", { class: "title-slot-wrap" },
        draft.title.length ? makeTile("title", draft.title[0], 0) : makeEmptySlot("title", 0, draft.none_title ? "Marked none" : "Drop title here"),
      ),
    );
    attachDropHandlers(titleBucket, "title", 0);

    const snapSlots = [0, 1, 2, 3].map((i) =>
      draft.snap[i]
        ? makeTile("snap", draft.snap[i], i)
        : makeEmptySlot("snap", i, draft.snap.length === 0 && draft.none_snap ? "Marked none" : "Drop gameplay here")
    );
    const snapBucket = h("div", { class: "bucket bucket-snap" },
      h("div", { class: "bucket-lbl" }, h("span", null, `Gameplay (${draft.snap.length}/4)`), h("span", null, "drag onto a slot to swap")),
      h("div", { class: "snap-grid" }, ...snapSlots),
    );
    attachDropHandlers(snapBucket, "snap", -1);

    const bucketsEl = h("div", { class: "buckets" }, titleBucket, snapBucket);

    const stripEl = h("div", { class: "rej-strip" }, ...turnedDown.map((t, ti) => {
      const rImg = h("img", {
        src: frameUrl(g, t.take),
        class: "px",
        loading: "lazy",
        alt: t.take,
        draggable: "false",
        onload: scheduleFit,
        onclick: () => openLightbox(lbItems, draft.title.length + draft.snap.length + ti),
      });
      const rTile = h("div", { class: "rej-tile" },
        h("div", { class: "rej-media" }, rImg),
        h("div", { class: "ft" },
          h("div", { class: "row", style: "justify-content:space-between;flex-wrap:nowrap" }, h("span", { style: t.reason ? "color:var(--bad)" : "color:var(--dim)" }, t.reason || t.kind), h("span", { class: "faint" }, t.frame != null ? `f:${t.frame}` : "")),
          h("div", { class: "row", style: "gap:4px;flex-wrap:nowrap" },
            h("button", { type: "button", class: "btn small", style: "padding:2px 5px;font-size:10.5px", title: "Inspect take facts", onclick: () => openTakeInspector(t.take) }, "i"),
            !PD.readOnly && h("button", { type: "button", class: "btn small", style: "flex:1;justify-content:center;padding:2px 4px;font-size:10.5px", onclick: () => dropOnSlot({ kind: "pool", index: -1, take: t.take }, "title", 0) }, "Title"),
            !PD.readOnly && h("button", {
              type: "button",
              class: "btn small",
              style: "flex:1;justify-content:center;padding:2px 4px;font-size:10.5px",
              onclick: () => {
                if (draft.snap.length >= 4) toast("Gameplay has 4/4: drag onto a slot to swap.", true);
                else dropOnSlot({ kind: "pool", index: -1, take: t.take }, "snap", -1);
              },
            }, "Play"),
            !PD.readOnly && t.reason === "boot" && h("button", {
              type: "button", class: "btn small", style: "padding:2px 4px;font-size:10.5px", onclick: async () => {
                try { await api("/api/screens/teach", { method: "POST", json: { system: g.system, sha1: g.sha1, take: t.take } }); toast("Added screen to screens/" + g.system + ".tsv"); } catch (e) { toast(e.message, true); }
              }
            }, "Teach"),
          ),
        ),
      );
      bindDragSource(rTile, "pool", ti, t.take);
      return rTile;
    }));
    PD.enableHorizWheel(stripEl);

    const rejBox = h("div", { class: "rej-box" },
      h("div", { class: "row" }, h("span", { class: "mono faint", style: "font-size:10.5px;text-transform:uppercase" }, `Other & Turned-Down Takes (${turnedDown.length})`), h("span", { class: "spacer" }), h("span", { class: "mono faint", style: "font-size:10.5px" }, "drag onto title or gameplay to swap")),
      turnedDown.length ? stripEl : h("div", { class: "rej-empty" }, "No other takes - drag a pick here to turn it down"),
    );
    attachDropHandlers(rejBox, "pool", -1);

    top.classList.add("rv-head");
    const tabsEl = h("div", { class: "tabs rv-tabs" }, ...listTabs);
    const shellEl = h("div", { class: "rv-shell" }, top, tabsEl, headInfo, bucketsEl, acts, rejBox);

    mount(main,
      shellEl,
      pagerBar,
      h("div", { class: "card row", style: "margin-top:10px;padding:8px 14px" },
        h("span", { class: "mono dim", style: "font-size:11.5px" }, replayData
          ? `verdicts replay: ${replayData.caught}/${replayData.bad_total} bad caught (${replayData.catch_rate != null ? replayData.catch_rate.toFixed(1) + "%" : "-"}), ${replayData.wrong} good turned down`
          : "verdicts replay checks how well the rules match your marks"),
        h("span", { class: "spacer" }),
        h("button", {
          type: "button", class: "btn small", onclick: async () => {
            try {
              const r = await api("/api/verdicts/replay");
              if (!active()) return;
              replayData = r;
              draw();
            } catch (e) { toast(e.message, true); }
          }
        }, "Run Replay"),
      ),
    );
    stripEl.scrollLeft = rejScrollLeft;

    const fitReviewStage = () => {
      if (!active() || gridMode || !bucketsEl.isConnected) return;
      const rot = ((g.rotate || 0) % 360 + 360) % 360;
      const swapped = rot === 90 || rot === 270;
      const fw = g.av && g.av.width;
      const fh = g.av && g.av.height;
      const loadedImg = [...bucketsEl.querySelectorAll("img"), ...rejBox.querySelectorAll("img")].find((im) => im.naturalWidth > 0 && im.naturalHeight > 0);
      const rawAr = Math.min(3.0, Math.max(0.4, loadedImg ? loadedImg.naturalWidth / loadedImg.naturalHeight : (fw > 0 && fh > 0 ? fw / fh : 4 / 3)));
      const ar = swapped ? 1 / rawAr : rawAr;

      if (window.innerWidth <= 980) {
        bucketsEl.style.gridTemplateColumns = "";
        bucketsEl.querySelectorAll(".frame-media, .slot-empty").forEach((el) => {
          el.style.width = "";
          el.style.height = "";
        });
        bucketsEl.querySelectorAll(".frame-media img").forEach((im) => {
          const box = im.parentElement;
          PD.fitImg(im, box.clientWidth, box.clientHeight, rot, fw, fh);
        });
      } else {
        const W = bucketsEl.clientWidth;
        if (W > 0) {
          const docTop = bucketsEl.getBoundingClientRect().top + window.scrollY;
          const bottomReserve = acts.offsetHeight + rejBox.offsetHeight + 24;
          const availH = Math.max(300, window.innerHeight - docTop - bottomReserve);
          const colGap = 10;
          const cellGap = 8;
          const bPadX = 18;
          const bPadY = 18;
          const lbl = bucketsEl.querySelector(".bucket-lbl");
          const bHead = (lbl ? lbl.offsetHeight : 16) + 6;
          const capH = 23;
          const overheadW = 2 * bPadX + colGap + cellGap + 6;
          const htByW = ((W - overheadW) / ar + capH + cellGap) / 2;
          const htByH = availH - bPadY - bHead - capH;
          const ht = Math.max(180, Math.floor(Math.min(htByH, htByW)));
          const hg = Math.max(80, Math.floor((ht - capH - cellGap) / 2));
          const wt = Math.max(120, Math.floor(ht * ar));
          const wg = Math.max(80, Math.floor(hg * ar));
          bucketsEl.style.gridTemplateColumns = `${wt + bPadX + 2}px ${2 * wg + cellGap + bPadX + 4}px`;

          titleBucket.querySelectorAll(".frame-media").forEach((el) => { el.style.width = `${wt}px`; el.style.height = `${ht}px`; });
          titleBucket.querySelectorAll(".slot-empty").forEach((el) => { el.style.width = `${wt + 2}px`; el.style.height = `${ht + capH}px`; });
          titleBucket.querySelectorAll(".frame-media img").forEach((im) => PD.fitImg(im, wt, ht, rot, fw, fh));

          snapBucket.querySelectorAll(".frame-media").forEach((el) => { el.style.width = `${wg}px`; el.style.height = `${hg}px`; });
          snapBucket.querySelectorAll(".slot-empty").forEach((el) => { el.style.width = `${wg + 2}px`; el.style.height = `${hg + capH}px`; });
          snapBucket.querySelectorAll(".frame-media img").forEach((im) => PD.fitImg(im, wg, hg, rot, fw, fh));
        }
      }

      rejBox.querySelectorAll(".rej-media").forEach((m) => {
        const im = m.querySelector("img");
        if (!im) return;
        if (swapped) {
          PD.fitImg(im, m.clientWidth, m.clientHeight, rot, fw, fh);
        } else {
          im.style.width = "";
          im.style.height = "";
          im.style.objectFit = "";
          im.style.transform = rot === 180 ? "rotate(180deg)" : "";
        }
      });
    };
    curFitFn = fitReviewStage;
    fitReviewStage();
    scheduleFit();
  }

  const onKey = (e) => {
    if (e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.target.matches("input,textarea,select,button,a,[contenteditable]") || PD.lbState || !document.getElementById("modal").hidden) return;
    if (!data || !data.games.length) return;
    const k = e.key.toLowerCase();
    if (k === "g") { gridMode = !gridMode; draw(); return; }
    if (gridMode) return;
    const g = data.games[idx];
    if (e.key === "ArrowRight") { if (!saving) goTo(idx + 1); }
    else if (e.key === "ArrowLeft") { if (!saving) goTo(idx - 1); }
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
    else if (k === "r") { openReasonModal(g); }
    else if (k === "a") { toggleAdult(g); }
    else if (k === "c") { toggleComplete(g); }
    else if (k === "w") { toggleRotate(g); }
    else if (k === "u" && undoStack.length) { draft = JSON.parse(undoStack.pop()); draw(); }
  };
  document.addEventListener("keydown", onKey);
  PD.curCleanup = () => {
    alive = false;
    curFitFn = null;
    if (resizeRaf) { cancelAnimationFrame(resizeRaf); resizeRaf = 0; }
    if (resizeObs) resizeObs.disconnect();
    window.removeEventListener("resize", onWinResize);
    document.removeEventListener("keydown", onKey);
  };
  await load(false);
};
