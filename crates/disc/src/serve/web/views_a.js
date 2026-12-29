/* Views: Overview (#/), Pipeline Summary (#/summary), and First-Run Welcome Wizard (#/welcome). */
"use strict";

const STRIPE_PALETTE = ["#b48ead", "#8fc98b", "#e0b25c", "#9d8cc4", "#d9773a", "#e5797b"];

function sysStripe(id) {
  let hash = 0;
  for (let i = 0; i < id.length; i++) hash = (hash * 31 + id.charCodeAt(i)) | 0;
  return STRIPE_PALETTE[Math.abs(hash) % STRIPE_PALETTE.length];
}

PD.viewers.overview = async function (main) {
  const seq = PD.routeSeq;
  const active = () => PD.routeSeq === seq;
  const ov = await api("/api/overview");
  if (!active()) return;
  PD.overview = ov;
  updateRail();

  const t = ov.totals || {};
  const pct = t.games > 0 ? ((t.finished / t.games) * 100).toFixed(1) : "0.0";

  const calloutSlot = h("div");
  const lnKpiVal = h("div", { class: "val" }, "-");
  const lnKpiSub = h("div", { class: "sub" }, "checking sibling...");

  const applySibling = (sib) => {
    if (!active()) return;
    const missing = sib && sib.liner_notes && sib.liner_notes.missing_count;
    if (sib && sib.liner_notes && sib.liner_notes.configured) {
      mount(calloutSlot, h("div", { class: "callout" },
        h("img", { src: "/assets/liner-mark.svg", alt: "", width: 32, height: 32 }),
        h("div", { class: "grow" },
          h("b", null, sib.liner_notes.reachable
            ? (missing ? `Liner Notes has ${fmt(missing)} shelf games without screenshots` : "Connected to sibling Liner Notes")
            : "Liner Notes sibling is currently unreachable"),
          h("span", null, `${sib.liner_notes.url} | prioritized via games/*.tsv (--by-game)`),
        ),
        !PD.readOnly && h("button", {
          type: "button", class: "btn amber small", onclick: async () => {
            try {
              const r = await api("/api/sibling/pull", { method: "POST", json: {} });
              toast(`Pulled ${r.updated.length} system game lists.`);
              if (active()) PD.viewers.overview(main);
            } catch (e) { toast(e.message, true); }
          }
        }, "Pull games/*.tsv"),
        !PD.readOnly && missing > 0 && h("button", {
          type: "button", class: "btn primary small", onclick: async () => {
            try {
              await api("/api/jobs/batch", { method: "POST", json: { by_game: true } });
              toast("Batch capture launched for missing games.");
              location.hash = "#/capture";
            } catch (e) { toast(e.message, true); }
          }
        }, `Capture ${fmt(missing)} missing`),
      ));
    } else {
      mount(calloutSlot);
    }
    lnKpiVal.textContent = sib && sib.frames_out && sib.frames_out.configured ? fmt(sib.frames_out.index_takes) : "-";
    lnKpiSub.textContent = sib && sib.frames_out && sib.frames_out.configured
      ? (sib.frames_out.has_not_for_upload ? "NOT-FOR-UPLOAD set" : "ready to sync")
      : sib ? "configure frames_out_dir" : "checking sibling...";
  };

  const kpis = h("div", { class: "kpis" },
    h("div", { class: "kpi plum" },
      h("div", { class: "lbl" }, "Captured"),
      h("div", { class: "val" }, fmt(t.games)),
      h("div", { class: "sub" }, `${fmt(ov.failed_total)} failed | ${fmt(ov.scripts_total)} scripts`),
    ),
    h("div", { class: "kpi good" },
      h("div", { class: "lbl" }, "Finished"),
      h("div", { class: "val" }, fmt(t.finished), h("small", null, `${pct}%`)),
      h("div", { class: "sub" }, `${fmt(t.unchecked)} unchecked | ${fmt(t.pending)} pending`),
    ),
    h("div", { class: "kpi amber" },
      h("div", { class: "lbl" }, "Synced to LN"),
      lnKpiVal,
      lnKpiSub,
    ),
    h("div", { class: "kpi teal" },
      h("div", { class: "lbl" }, "Formulas"),
      h("div", { class: "val" }, fmt(ov.formulas_total)),
      h("div", { class: "sub" }, ov.replay_summary && ov.replay_summary.catch_rate != null ? `rules catch ${ov.replay_summary.catch_rate.toFixed(1)}%` : `${fmt(ov.adult)} adult tagged`),
    ),
  );

  const cards = (ov.systems || []).map((s) => {
    const c = s.count;
    const total = Math.max(c.games, 1);
    const doneW = (c.finished / total) * 100;
    const revW = (c.unchecked / total) * 100;
    const pendW = ((c.pending + c.blocked) / total) * 100;
    const donePct = c.games > 0 ? Math.round((c.finished / c.games) * 100) : 0;
    return h("div", { class: "sys-card", style: `--stripe:${sysStripe(s.id)}` },
      h("div", { class: "sys-top" },
        h("b", null, s.name),
        h("span", null, `${s.core} (${s.id})`),
      ),
      h("div", { class: "sys-meta" },
        h("span", null, `${fmt(c.finished)} / ${fmt(c.games)} finished`),
        h("span", null, `${donePct}%`),
      ),
      h("div", { class: "seg-bar" },
        h("i", { class: "g", style: `width:${doneW}%` }),
        h("i", { class: "p", style: `width:${revW}%` }),
        h("i", { class: "w", style: `width:${pendW}%` }),
      ),
      s.note ? h("p", { class: "sys-note" }, s.note) : null,
      h("div", { class: "sys-pills" },
        h("a", { class: "pill plum", href: `#/review/${s.id}?list=unchecked` }, `Unchecked ${fmt(c.unchecked)}`),
        s.new_picks > 0 && h("a", { class: "pill plum", href: `#/review/${s.id}?list=new` }, `New ${fmt(s.new_picks)}`),
        c.pending > 0 && h("a", { class: "pill warn", href: `#/review/${s.id}?list=pending` }, `Pending ${fmt(c.pending)}`),
        c.blocked > 0 && h("a", { class: "pill", href: `#/review/${s.id}?list=blocked` }, `Blocked ${fmt(c.blocked)}`),
        !PD.readOnly && h("button", {
          type: "button", class: "pill", style: "cursor:pointer", onclick: async () => {
            try {
              await api("/api/jobs/batch", { method: "POST", json: { system: s.id, by_game: true } });
              toast(`Batch queued for ${s.name}.`);
              location.hash = "#/capture";
            } catch (e) { toast(e.message, true); }
          }
        }, "Batch"),
        !PD.readOnly && h("a", { class: "pill", href: `#/capture?tab=scan&system=${s.id}` }, "Scan"),
      ),
    );
  });

  const setsSection = (ov.sets && ov.sets.length)
    ? [
        h("div", { class: "sec-head" }, h("h2", null, "Review sets"), h("span", null, "named subsets from board.toml and review/*.txt")),
        h("div", { class: "grid-2" }, ...ov.sets.map((st) =>
          h("a", { class: "card", href: `#/review/${st.id}?set=${encodeURIComponent(st.set)}`, style: "text-decoration:none" },
            h("div", { class: "row" }, h("b", { style: "font-family:var(--serif);font-size:15px" }, st.name), h("span", { class: "spacer" }), h("span", { class: "pill plum" }, `${fmt(st.count)} games`)),
            st.note ? h("p", { class: "sys-note" }, st.note) : null,
          )
        )),
      ]
    : [];

  mount(main,
    h("div", { class: "page-head" },
      h("div", null, h("h1", null, "Studio Overview"), h("p", null, "Capture, review, hand play, replay formulas, and sync straight to Liner Notes.")),
      h("div", { class: "tabs", style: "margin:0" },
        h("a", { class: "tab on", href: "#/" }, "Overview"),
        h("a", { class: "tab", href: "#/summary" }, "Summary & Flow"),
        ov.adult > 0 && h("a", { class: "tab", href: "#/review/adult?list=adult" }, `Adult (${fmt(ov.adult)})`),
      ),
    ),
    calloutSlot,
    kpis,
    h("div", { class: "sec-head" }, h("h2", null, "Systems"), h("span", null, `${ov.systems.length} captured systems`)),
    cards.length
      ? h("div", { class: "grid-2" }, ...cards)
      : h("div", { class: "card empty" },
          h("h2", null, "No captures yet"),
          h("p", null, "Point Picture Disc at a ROM folder and run your first scan or batch capture."),
          !PD.readOnly && h("div", { class: "row", style: "justify-content:center;margin-top:14px" },
            h("a", { class: "btn primary", href: "#/welcome" }, "Run Setup Wizard"),
          ),
        ),
    ...setsSection,
  );
  window.onPDSibling = applySibling;
  applySibling(PD.sibling);
  if (!PD.sibling && !PD.siblingLoading) {
    PD.siblingLoading = true;
    api("/api/sibling").then((s) => {
      PD.sibling = s;
      updateRail();
      if (window.onPDSibling) window.onPDSibling(s);
    }).catch(() => null).finally(() => {
      PD.siblingLoading = false;
    });
  }
};

PD.viewers.summary = async function (main) {
  const seq = PD.routeSeq;
  const active = () => PD.routeSeq === seq;
  const ov = await api("/api/overview");
  if (!active()) return;
  PD.overview = ov;
  updateRail();
  const t = ov.totals || {};

  const buckets = { later: [], capturing: [], suggested: [], review: [], settled: [] };
  ov.systems.forEach((s) => {
    const c = s.count;
    if (c.games === 0) buckets.later.push(s);
    else if (c.unchecked === 0 && c.pending === 0) buckets.settled.push(s);
    else if (c.suggested > 0 && c.finished === 0) buckets.suggested.push(s);
    else if (c.finished > 0 || c.pending > 0) buckets.review.push(s);
    else buckets.capturing.push(s);
  });

  const col = (cls, title, items) => h("div", { class: `f-col ${cls}` },
    h("b", null, title),
    h("div", { class: "f-cnt" }, String(items.length)),
    h("div", { class: "f-tags" }, ...items.slice(0, 12).map((s) => h("a", { class: "pill", href: `#/review/${s.id}` }, s.id))),
  );

  const drawer = h("div", { class: "dag-drawer" },
    h("div", null, h("b", null, `Finished: ${fmt(t.finished)} games`), h("p", { class: "dim", style: "font-size:12.5px" }, "Click any node in the diagram to inspect pipeline counts.")),
    h("span", { class: "pill good" }, `Full 1+4: ${fmt(t.full)}`),
  );

  const nodeInfo = {
    tracked: ["Captured Dumps", `Total captured game entries across ${ov.systems.length} systems.`, `Failed: ${fmt(ov.failed_total)}`],
    finished: ["Finished", "Every kept take reviewed with title and gameplay (or marked complete).", `Full 1+4: ${fmt(t.full)} | Complete: ${fmt(t.complete)} | Partial: ${fmt(t.partial)}`],
    unchecked: ["Unchecked", "Kept takes without verdicts yet.", `Suggested: ${fmt(t.suggested)} | Raw: ${fmt(t.raw)}`],
    pending: ["Pending", "Marked games waiting for a real title or gameplay frame.", `Queue search / hand play`],
    blocked: ["Blocked with Reason", "Pending games explained in reasons.tsv.", Object.entries(t.reasons || {}).map(([k, v]) => `${k}: ${v}`).join(", ") || "none"],
    formulas: ["Capture Formulas", "Deterministic replay recipes (zero images) exported from reports and verdicts.", `${fmt(ov.formulas_total)} formulas | ${fmt(ov.scripts_total)} scripts`],
  };

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.setAttribute("viewBox", "0 0 760 210");
  svg.setAttribute("class", "dag-svg");
  const mk = (tag, attrs, text) => {
    const el = document.createElementNS(svgNS, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    if (text != null) el.textContent = text;
    return el;
  };
  [
    "M176 96 C210 96 210 46 250 46",
    "M176 104 C210 104 210 104 250 104",
    "M176 112 C210 112 210 162 250 162",
    "M420 46 C460 46 460 46 500 46",
    "M420 162 C460 162 460 162 500 162",
  ].forEach((d) => svg.appendChild(mk("path", { d, stroke: "#b48ead", "stroke-width": 2.4, fill: "none", opacity: "0.5" })));

  const drawNode = (key, x, y, lbl, val, sub, color) => {
    const g = mk("g", { class: "dag-node" + (key === "finished" ? " sel" : "") });
    g.appendChild(mk("rect", { class: "bg", x, y, width: 170, height: 50, rx: 7 }));
    g.appendChild(mk("rect", { x, y, width: 4, height: 50, rx: 2, fill: color }));
    g.appendChild(mk("text", { x: x + 14, y: y + 17, fill: "#aaa294", "font-family": "IBM Plex Mono, monospace", "font-size": 10 }, lbl));
    g.appendChild(mk("text", { x: x + 14, y: y + 36, fill: "#ece7dc", "font-family": "Source Serif 4, serif", "font-size": 18, "font-weight": 600 }, val));
    g.appendChild(mk("text", { x: x + 158, y: y + 36, fill: "#9b9385", "font-family": "IBM Plex Mono, monospace", "font-size": 9.5, "text-anchor": "end" }, sub));
    g.addEventListener("click", () => {
      svg.querySelectorAll(".dag-node").forEach((n) => n.classList.remove("sel"));
      g.classList.add("sel");
      const info = nodeInfo[key];
      mount(drawer,
        h("div", null, h("b", null, info[0]), h("p", { class: "dim", style: "font-size:12.5px" }, info[1])),
        h("span", { class: key === "formulas" ? "pill teal" : "pill good" }, info[2]),
      );
    });
    svg.appendChild(g);
  };
  drawNode("tracked", 6, 80, "CAPTURED", fmt(t.games), `${ov.systems.length} sys`, "#f2e8d5");
  drawNode("finished", 250, 21, "FINISHED", fmt(t.finished), `${fmt(t.full)} full`, "#8fc98b");
  drawNode("unchecked", 250, 80, "UNCHECKED", fmt(t.unchecked), `${fmt(t.suggested)} sugg`, "#b48ead");
  drawNode("pending", 250, 138, "PENDING", fmt(t.pending), "gaps", "#e0b25c");
  drawNode("blocked", 500, 138, "BLOCKED", fmt(t.blocked), "reasons.tsv", "#8c96a0");
  drawNode("formulas", 500, 21, "FORMULAS", fmt(ov.formulas_total), "replayable", "#7cc4c0");

  const tableRows = ov.systems.map((s) => h("tr", null,
    h("td", null, h("a", { href: `#/review/${s.id}`, style: "text-decoration:none;font-weight:600" }, s.name)),
    h("td", { class: "mono faint" }, s.core),
    h("td", { class: "num" }, fmt(s.count.games)),
    h("td", { class: "num", style: "color:var(--good)" }, fmt(s.count.finished)),
    h("td", { class: "num", style: "color:var(--plum)" }, fmt(s.count.unchecked)),
    h("td", { class: "num", style: "color:var(--warn)" }, fmt(s.count.pending)),
    h("td", { class: "num" }, fmt(s.count.blocked)),
    h("td", { class: "num" }, fmt(s.formulas_files)),
    h("td", { class: "num" }, fmt(s.count.failed)),
  ));

  mount(main,
    h("div", { class: "page-head" },
      h("div", null, h("h1", null, "Pipeline Summary & Flow"), h("p", null, "Live funnel across all captured systems without double-counting review sets.")),
      h("div", { class: "tabs", style: "margin:0" },
        h("a", { class: "tab", href: "#/" }, "Overview"),
        h("a", { class: "tab on", href: "#/summary" }, "Summary & Flow"),
      ),
    ),
    h("div", { class: "funnel" },
      col("", "Not started", buckets.later),
      col("", "Capturing", buckets.capturing),
      col("warn", "Suggested", buckets.suggested),
      col("warn", "In review", buckets.review),
      col("done", "Settled", buckets.settled),
    ),
    h("div", { class: "sec-head" }, h("h2", null, "Game-flow diagram"), h("span", null, "interactive")),
    h("div", { class: "dag-wrap" }, svg, drawer),
    h("div", { class: "sec-head" }, h("h2", null, "Per-system breakdown"), h("span", null, `${ov.systems.length} systems`)),
    h("div", { class: "tbl-wrap" },
      h("table", null,
        h("thead", null, h("tr", null,
          h("th", null, "System"), h("th", null, "Core"), h("th", { class: "num" }, "Games"),
          h("th", { class: "num" }, "Finished"), h("th", { class: "num" }, "Unchecked"),
          h("th", { class: "num" }, "Pending"), h("th", { class: "num" }, "Blocked"),
          h("th", { class: "num" }, "Formulas"), h("th", { class: "num" }, "Failed"),
        )),
        h("tbody", null, ...tableRows),
      ),
    ),
  );
};

PD.viewers.welcome = async function (main) {
  const seq = PD.routeSeq;
  const active = () => PD.routeSeq === seq;
  const cfgRes = await api("/api/config");
  if (!active()) return;
  const c = cfgRes.config;
  let step = 1;
  const draft = {
    roms_dir: c.roms_dir || "",
    cores_dir: c.cores_dir || "",
    bios_dir: c.bios_dir || "",
    liner_notes_url: c.liner_notes_url || "",
    frames_out_dir: c.frames_out_dir || "",
    masters_dir: c.masters_dir || "",
    auto_sync_own: Boolean(c.auto_sync_own),
    allow_noncommercial: Boolean(c.allow_noncommercial),
    default_jobs: c.default_jobs || 4,
    default_pace: c.default_pace ?? 1.0,
  };

  function render() {
    if (!active()) return;
    const steps = ["Welcome", "Library & Liner Notes", "Cores & BIOS", "Dump Lists"];
    let title = "", lede = "", content = null;
    if (step === 1) {
      title = "Own your shelf's screenshots";
      lede = "Picture Disc runs libretro cores headless against games you own, picks crisp title screens and real gameplay, and hands them straight to Liner Notes.";
      content = h("div", { class: "card" },
        h("p", { class: "dim" }, "Nothing ships with ROMs, BIOS files, or cores. Every frame is deterministic and keyed by the SHA-1 of the dump it came from."),
      );
    } else if (step === 2) {
      title = "Connect your library and Liner Notes";
      lede = "Liner Notes is optional. Set both paths to pull missing shelf games and drop reviewed PNGs into its local frames folder.";
      content = h("div", { class: "wf-fields" },
        h("label", { class: "field" }, "ROM library folder (read-only)", h("input", { class: "text mono", value: draft.roms_dir, disabled: c.pinned.roms_dir, placeholder: "/roms", oninput: (e) => draft.roms_dir = e.target.value })),
        h("label", { class: "field" }, "Liner Notes URL (optional sibling)", h("input", { class: "text mono ln", value: draft.liner_notes_url, disabled: c.pinned.liner_notes_url, placeholder: "http://liner-notes:8460", oninput: (e) => draft.liner_notes_url = e.target.value })),
        h("label", { class: "field" }, "Liner Notes frames/ folder (writable)", h("input", { class: "text mono ln", value: draft.frames_out_dir, disabled: c.pinned.frames_out_dir, placeholder: "/frames", oninput: (e) => draft.frames_out_dir = e.target.value })),
        h("label", { class: "wf-check" },
          h("input", { type: "checkbox", checked: draft.auto_sync_own, onchange: (e) => draft.auto_sync_own = e.target.checked }),
          h("span", null, "Auto-sync publish --own after review (writes NOT-FOR-UPLOAD guard)"),
        ),
      );
    } else if (step === 3) {
      title = "Cores and BIOS directories";
      lede = "Cores are built from pinned commits on this machine. Non-commercial cores stay off unless you opt in.";
      content = h("div", { class: "wf-fields" },
        h("label", { class: "field" }, "Cores directory", h("input", { class: "text mono", value: draft.cores_dir, disabled: c.pinned.cores_dir, oninput: (e) => draft.cores_dir = e.target.value })),
        h("label", { class: "field" }, "BIOS directory (optional)", h("input", { class: "text mono", value: draft.bios_dir, disabled: c.pinned.bios_dir, placeholder: "/bios", oninput: (e) => draft.bios_dir = e.target.value })),
        h("label", { class: "wf-check" },
          h("input", { type: "checkbox", checked: draft.allow_noncommercial, onchange: (e) => draft.allow_noncommercial = e.target.checked }),
          h("span", null, "Allow building non-commercial pinned cores (neocd, cap32, potator, picodrive, snes9x)"),
        ),
      );
    } else {
      title = "Dump lists and finish";
      lede = "Save this setup, then update libretro-database DATs (or import a TOSEC pack) from Cores & Lists.";
      content = h("div", { class: "wf-fields" },
        h("label", { class: "field" }, "Optional masters repo (maintainers only)", h("input", { class: "text mono", value: draft.masters_dir, disabled: c.pinned.masters_dir, placeholder: "~/Sites/masters", oninput: (e) => draft.masters_dir = e.target.value })),
        h("div", { class: "grid-2" },
          h("label", { class: "field" }, "Default workers", h("input", { class: "text mono", type: "number", min: "1", max: "32", value: draft.default_jobs, oninput: (e) => draft.default_jobs = Number(e.target.value) || 4 })),
          h("label", { class: "field" }, "Default pace (x CPU)", h("input", { class: "text mono", type: "number", step: "0.1", min: "0", max: "10", value: draft.default_pace, oninput: (e) => { const n = Number(e.target.value); draft.default_pace = Number.isFinite(n) && e.target.value !== "" ? n : 1.0; } })),
        ),
      );
    }

    mount(main,
      h("div", { class: "wf" },
        h("div", { class: "wf-top" },
          h("a", { class: "brand", href: "#/" }, h("img", { src: "/assets/mark.svg", width: 28, height: 28, alt: "" }), h("div", { class: "brand-copy" }, h("span", { style: "font-size:18px" }, "Picture ", h("em", null, "Disc")))),
          h("ol", { class: "wf-track" }, ...steps.map((lbl, i) =>
            h("li", { class: i + 1 < step ? "done" : i + 1 === step ? "now" : "" }, h("b", null, String(i + 1)), lbl)
          )),
          h("a", { href: "#/", style: "color:var(--plum);font-size:13px;text-decoration:none" }, "Skip"),
        ),
        h("div", { class: "wf-body" },
          h("div", { class: "wf-words" },
            h("div", { class: "wf-eyebrow" }, `Step ${step} of 4`),
            h("h1", null, title),
            h("p", { class: "wf-lede" }, lede),
            content,
          ),
          h("div", { class: "wf-sleeve" },
            h("div", { class: "wf-disc" }),
            h("div", { class: "wf-jacket" },
              h("div", { class: "wf-bands" }, h("i"), h("i", { class: "dark" })),
              h("b", null, "Picture Disc"),
              h("span", null, "DC-03 | Own Your Shelf"),
              h("ol", null,
                h("li", null, "SIDE A  Capture & Pick"),
                h("li", null, "SIDE B  Review & Play"),
                h("li", null, "SYNC    Liner Notes --own"),
              ),
            ),
          ),
        ),
        h("div", { class: "wf-foot" },
          h("span", { class: "faint" }, "Settings are saved to studio.toml in your work folder."),
          h("div", { class: "row" },
            step > 1 && h("button", { type: "button", class: "btn", onclick: () => { step--; render(); } }, "Back"),
            step < 4
              ? h("button", { type: "button", class: "btn primary", onclick: () => { step++; render(); } }, `Next: ${steps[step]}`)
              : h("button", {
                  type: "button", class: "btn primary", onclick: async () => {
                    try {
                      const payload = Object.assign({}, draft, { setup_done: true });
                      Object.keys(c.pinned).forEach((k) => { if (c.pinned[k]) delete payload[k]; });
                      const res = await api("/api/config", { method: "POST", json: payload });
                      PD.config = res.config;
                      toast("Setup saved.");
                      if (active()) location.hash = "#/";
                    } catch (e) { toast(e.message, true); }
                  }
                }, "Save & Open Studio"),
          ),
        ),
      )
    );
  }
  render();
};
