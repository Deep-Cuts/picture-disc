/* Picture Disc Studio (DC-03) core shell, router, API client, SSE, search, and overlays. */
"use strict";

const PD = (window.PD = {
  config: null,
  readOnly: false,
  systems: [],
  overview: null,
  sibling: null,
  publishDiff: null,
  jobs: [],
  sse: null,
  viewers: {},
  curCleanup: null,
  lbState: null,
  routeSeq: 0,
});

function mount(el, ...children) {
  el.replaceChildren(...children.flat(Infinity).filter((c) => c != null && c !== false));
}

function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v == null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "style") el.style.cssText = v;
      else if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v);
      else if (v === true) el.setAttribute(k, "");
      else el.setAttribute(k, String(v));
    }
  }
  for (const ch of children.flat(Infinity)) {
    if (ch == null || ch === false) continue;
    el.appendChild(typeof ch === "string" || typeof ch === "number" ? document.createTextNode(String(ch)) : ch);
  }
  return el;
}

function fmt(n) {
  return Number(n || 0).toLocaleString();
}

function shortSha(s) {
  return s && s.length > 10 ? s.slice(0, 6) + ".." + s.slice(-4) : s || "";
}

function toast(msg, err) {
  const el = document.getElementById("toast");
  el.textContent = msg;
  el.className = "toast on" + (err ? " err" : "");
  clearTimeout(toast._t);
  toast._t = setTimeout(() => { el.className = "toast"; }, 3200);
}

async function api(path, opts) {
  const o = opts || {};
  const headers = Object.assign({}, o.headers || {});
  const method = (o.method || "GET").toUpperCase();
  if (method !== "GET" && method !== "HEAD") {
    headers["X-Picture-Disc"] = "1";
    if (o.json !== undefined) headers["Content-Type"] = "application/json";
  }
  const resp = await fetch(path, {
    method,
    headers,
    body: o.json !== undefined ? JSON.stringify(o.json) : o.body,
  });
  let data = null;
  const ct = resp.headers.get("content-type") || "";
  if (ct.includes("application/json")) {
    data = await resp.json().catch(() => null);
  } else {
    data = await resp.text().catch(() => "");
  }
  if (!resp.ok) {
    const msg = (data && data.error) || ("HTTP " + resp.status);
    throw new Error(msg);
  }
  return data;
}

PD.fitImg = function (img, boxW, boxH, rotate, fallbackW, fallbackH) {
  const deg = ((rotate || 0) % 360 + 360) % 360;
  const nw = img.naturalWidth || fallbackW || 0;
  const nh = img.naturalHeight || fallbackH || 0;
  if (!nw || !nh) {
    img.style.width = "100%";
    img.style.height = "100%";
    img.style.objectFit = "contain";
    img.style.transform = deg ? `rotate(${deg}deg)` : "";
    return;
  }
  if (!(boxW > 0 && boxH > 0)) return;
  const swapped = deg === 90 || deg === 270;
  const effW = swapped ? nh : nw;
  const effH = swapped ? nw : nh;
  const s = Math.min(boxW / effW, boxH / effH);
  img.style.objectFit = "";
  img.style.width = Math.max(1, Math.round(nw * s)) + "px";
  img.style.height = Math.max(1, Math.round(nh * s)) + "px";
  img.style.transform = deg ? `rotate(${deg}deg)` : "";
  img.classList.toggle("px", s >= 1 && nw <= 512);
};

PD.enableHorizWheel = function (el) {
  el.addEventListener("wheel", (e) => {
    if (el.scrollWidth <= el.clientWidth) return;
    if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      el.scrollLeft += e.deltaY;
      e.preventDefault();
    }
  }, { passive: false });
};

function openModal(title, bodyEl, footerEls, wide) {
  const modal = document.getElementById("modal");
  mount(modal,
    h("div", { class: "box" + (wide ? " wide" : ""), role: "dialog", "aria-modal": "true" },
      h("div", { class: "row" },
        h("h2", null, title),
        h("span", { class: "spacer" }),
        h("button", { type: "button", class: "btn small", onclick: closeModal }, "Close"),
      ),
      bodyEl,
      footerEls ? h("div", { class: "row" }, footerEls) : null,
    )
  );
  modal.hidden = false;
  modal.onclick = (e) => { if (e.target === modal) closeModal(); };
}

function closeModal() {
  const modal = document.getElementById("modal");
  modal.hidden = true;
  modal.replaceChildren();
}

function openLightbox(items, startIdx) {
  if (!items || !items.length) return;
  PD.lbState = { items, idx: startIdx || 0 };
  renderLightbox();
}

function sizeLightboxImg() {
  const st = PD.lbState;
  if (!st) return;
  const lb = document.getElementById("lightbox");
  const stage = lb.querySelector(".lb-stage");
  const img = stage && stage.querySelector("img");
  if (!stage || !img) return;
  PD.fitImg(img, stage.clientWidth, stage.clientHeight, st.items[st.idx].rotate || 0);
}

function renderLightbox() {
  const lb = document.getElementById("lightbox");
  const st = PD.lbState;
  if (!st) { lb.hidden = true; lb.replaceChildren(); return; }
  const it = st.items[st.idx];
  const img = h("img", { src: it.src, alt: it.label || "", class: "px", onload: sizeLightboxImg });
  const stage = h("div", { class: "lb-stage" }, img);
  lb.replaceChildren(
    stage,
    h("div", { class: "lb-bar" },
      h("button", { type: "button", class: "btn small", onclick: () => stepLightbox(-1) }, "Prev"),
      h("span", { class: "pill" }, `${it.label || ""} (${st.idx + 1}/${st.items.length})`),
      h("button", { type: "button", class: "btn small", onclick: () => stepLightbox(1) }, "Next"),
      h("button", { type: "button", class: "btn small", onclick: closeLightbox }, "Close"),
    )
  );
  lb.hidden = false;
  lb.onclick = (e) => { if (e.target === lb || e.target === stage) closeLightbox(); };
  if (img.complete && img.naturalWidth) requestAnimationFrame(sizeLightboxImg);
  else requestAnimationFrame(sizeLightboxImg);
}

function stepLightbox(d) {
  if (!PD.lbState) return;
  const n = PD.lbState.items.length;
  PD.lbState.idx = (PD.lbState.idx + d + n) % n;
  renderLightbox();
}

function closeLightbox() {
  PD.lbState = null;
  const lb = document.getElementById("lightbox");
  lb.hidden = true;
  lb.replaceChildren();
}

function updateRail() {
  const ov = PD.overview;
  const modeChip = document.getElementById("mode-chip");
  document.body.classList.toggle("read-only", PD.readOnly);
  modeChip.textContent = PD.readOnly ? "Read-only" : "Curate";
  modeChip.classList.toggle("ro", PD.readOnly);

  const activeJobs = PD.jobs.filter((j) => j.state === "running" || j.state === "paused" || j.state === "queued");
  const nj = document.getElementById("nav-jobs");
  nj.textContent = String(activeJobs.length);
  nj.hidden = activeJobs.length === 0;

  const rj = document.getElementById("rail-jobs");
  mount(rj,
    ...activeJobs.slice(0, 2).map((j) => {
      const pct = j.total > 0 ? Math.round((j.done / j.total) * 100) : (j.state === "queued" ? 10 : 40);
      return h("a", { class: "rail-job", href: "#/capture" },
        h("b", null, h("i", { class: "dot " + (j.state === "running" ? "live" : "amber") }), `${j.label}${j.total ? ` (${pct}%)` : j.state === "queued" ? " (queued)" : ""}`),
        h("div", { class: "mono faint", style: "font-size:10px;margin-top:2px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" }, j.current || j.state),
        h("div", { class: "bar" }, h("i", { style: `width:${pct}%` })),
      );
    })
  );

  if (ov) {
    const rev = document.getElementById("nav-review");
    const t = ov.totals || {};
    const inWork = t.in_work != null ? t.in_work : (t.unchecked || 0) + (t.pending || 0);
    rev.textContent = fmt(inWork);
    rev.hidden = inWork === 0;
    document.getElementById("corpus").textContent = `${ov.systems.length} systems | ${fmt(t.games)} games`;
    const setupLine = document.getElementById("setup-line");
    setupLine.hidden = PD.readOnly || Boolean(ov.setup_done);
    rev.title = `${fmt(inWork)} games in work (unchecked or needs play)`;
  }

  const np = document.getElementById("nav-publish");
  const mastersCfg = Boolean(ov && ov.masters && ov.masters.configured);
  if (mastersCfg) {
    const t = ov.totals || {};
    if ((t.unreleased || 0) > 0) {
      np.textContent = `+${fmt(t.unreleased)}`;
      np.title = `${fmt(t.unreleased)} finished games ready to publish to masters`;
      np.hidden = false;
    } else if ((t.staged || 0) > 0) {
      np.textContent = `${fmt(t.staged)} staged`;
      np.title = `${fmt(t.staged)} games staged in masters awaiting pressing`;
      np.hidden = false;
    } else {
      np.hidden = true;
    }
  } else if (PD.publishDiff && PD.publishDiff.frames_out_configured && PD.publishDiff.new_takes > 0) {
    np.textContent = `+${fmt(PD.publishDiff.new_takes)}`;
    np.title = `${fmt(PD.publishDiff.new_takes)} new --own takes for Liner Notes`;
    np.hidden = false;
  } else {
    np.hidden = true;
  }

  const sib = PD.sibling;
  const pill = document.getElementById("sib-pill");
  const state = document.getElementById("sib-state");
  if (sib && sib.liner_notes && sib.liner_notes.configured) {
    pill.hidden = false;
    state.textContent = sib.liner_notes.reachable ? "online" : "offline";
  } else if (sib && sib.frames_out && sib.frames_out.configured) {
    pill.hidden = false;
    state.textContent = `${fmt(sib.frames_out.index_takes)} takes`;
  } else {
    pill.hidden = true;
  }
}

function connectSSE() {
  if (PD.sse) { try { PD.sse.close(); } catch (_) {} }
  const es = new EventSource("/api/events");
  PD.sse = es;
  es.addEventListener("jobs", (e) => {
    const d = JSON.parse(e.data);
    PD.jobs = d.jobs || [];
    updateRail();
    if (window.onPDJobs) window.onPDJobs();
  });
  es.addEventListener("job_update", (e) => {
    const snap = JSON.parse(e.data);
    const idx = PD.jobs.findIndex((j) => j.id === snap.id);
    if (idx >= 0) PD.jobs[idx] = snap; else PD.jobs.unshift(snap);
    updateRail();
    if (window.onPDJobs) window.onPDJobs();
  });
  es.addEventListener("job_log", (e) => {
    const d = JSON.parse(e.data);
    const job = PD.jobs.find((j) => j.id === d.id);
    if (job) {
      job.done = d.done;
      job.total = d.total;
      job.current = d.current;
      job.logs = job.logs || [];
      job.logs.push(d.line);
      if (job.logs.length > 400) job.logs.shift();
      updateRail();
      if (window.onPDJobLog) window.onPDJobLog(d);
    }
  });
  es.onerror = () => {
    es.close();
    setTimeout(connectSSE, 4000);
  };
}

function parseHash() {
  let raw = location.hash.replace(/^#/, "");
  if (!raw) {
    const p = location.pathname;
    if (p === "/summary") raw = "/summary";
    else if (p === "/adult") raw = "/review/adult?list=adult";
    else if (p === "/all") raw = "/review/all" + location.search;
    else if (p && p !== "/") raw = "/review" + p + location.search;
    else raw = "/";
  }
  const [path, qs] = raw.split("?");
  const params = new URLSearchParams(qs || "");
  const parts = path.split("/").filter(Boolean);
  return { path: path || "/", parts, params };
}

function setActiveNav(key) {
  document.querySelectorAll("#nav a").forEach((a) => {
    a.classList.toggle("on", a.dataset.nav === key);
  });
}

async function route() {
  const seq = ++PD.routeSeq;
  if (PD.curCleanup) { try { PD.curCleanup(); } catch (_) {} PD.curCleanup = null; }
  window.onPDJobs = null;
  window.onPDJobLog = null;
  window.onPDSibling = null;
  document.body.classList.remove("nav-open");
  document.getElementById("rail-backdrop").hidden = true;

  const r = parseHash();
  const main = document.getElementById("main");
  const head = r.parts[0] || "";
  document.body.classList.toggle("welcome-mode", head === "welcome");
  document.body.classList.toggle("view-wide", head === "review" || head === "play");
  document.body.classList.toggle("view-review", head === "review");
  document.body.classList.toggle("view-play", head === "play");

  const loadTimer = setTimeout(() => {
    if (PD.routeSeq === seq) {
      main.replaceChildren(h("div", { class: "card empty" }, h("h2", null, "Loading..."), h("p", null, "Reading workspace data.")));
    }
  }, 150);

  try {
    if (head === "") {
      setActiveNav("home");
      await PD.viewers.overview(main);
    } else if (head === "summary") {
      setActiveNav("home");
      await PD.viewers.summary(main);
    } else if (head === "welcome") {
      setActiveNav("home");
      await PD.viewers.welcome(main);
    } else if (head === "capture") {
      setActiveNav("capture");
      await PD.viewers.capture(main, r.params);
    } else if (head === "review") {
      setActiveNav("review");
      await PD.viewers.review(main, r.parts[1] || "", r.params);
    } else if (head === "play") {
      setActiveNav("play");
      await PD.viewers.play(main, r.parts[1] || "", r.parts[2] || "");
    } else if (head === "formulas") {
      setActiveNav("formulas");
      await PD.viewers.formulas(main, r.params);
    } else if (head === "cores") {
      setActiveNav("cores");
      await PD.viewers.cores(main);
    } else if (head === "publish") {
      setActiveNav("publish");
      await PD.viewers.publish(main);
    } else {
      setActiveNav("home");
      await PD.viewers.overview(main);
    }
    clearTimeout(loadTimer);
    if (PD.routeSeq !== seq) return;
    main.focus();
  } catch (err) {
    clearTimeout(loadTimer);
    if (PD.routeSeq !== seq) return;
    main.replaceChildren(h("div", { class: "empty" }, h("h2", null, "Could not load view"), h("p", null, err.message)));
  }
}

function openQuickCapture() {
  const sysSel = h("select", { id: "qc-sys" },
    h("option", { value: "" }, "All systems"),
    ...PD.systems.map((s) => h("option", { value: s.id }, `${s.name} (${s.id})`))
  );
  const pathIn = h("input", { class: "text", id: "qc-path", placeholder: "Optional single ROM path inside roms_dir" });
  const walkChk = h("input", { type: "checkbox", id: "qc-walk" });
  const jobsIn = h("input", { class: "text", id: "qc-jobs", type: "number", min: "1", max: "32", value: String((PD.config && PD.config.default_jobs) || 4) });
  const body = h("div", { class: "wf-fields" },
    h("label", { class: "field" }, "System", sysSel),
    h("label", { class: "field" }, "Single file path (leave blank for batch)", pathIn),
    h("label", { class: "field" }, "Workers (--jobs)", jobsIn),
    h("label", { class: "row", style: "font-size:13px;" }, walkChk, "Enable walk (--walk) for computer loaders"),
  );
  openModal("Start Capture", body, [
    h("button", { type: "button", class: "btn", onclick: closeModal }, "Cancel"),
    h("button", {
      type: "button", class: "btn primary", onclick: async () => {
        try {
          const single = pathIn.value.trim();
          if (single) {
            await api("/api/jobs/capture", { method: "POST", json: { path: single, system: sysSel.value || undefined, walk: walkChk.checked } });
          } else {
            await api("/api/jobs/batch", { method: "POST", json: { system: sysSel.value || undefined, jobs: Number(jobsIn.value) || 4, by_game: true } });
          }
          toast("Capture job started.");
          closeModal();
          location.hash = "#/capture";
        } catch (e) { toast(e.message, true); }
      }
    }, "Launch"),
  ]);
}

async function boot() {
  const menuBtn = document.getElementById("menu-btn");
  const backdrop = document.getElementById("rail-backdrop");
  menuBtn.addEventListener("click", () => {
    const open = document.body.classList.toggle("nav-open");
    backdrop.hidden = !open;
    menuBtn.setAttribute("aria-expanded", String(open));
  });
  backdrop.addEventListener("click", () => {
    document.body.classList.remove("nav-open");
    backdrop.hidden = true;
    menuBtn.setAttribute("aria-expanded", "false");
  });
  document.getElementById("top-capture-btn").addEventListener("click", openQuickCapture);

  // Global search omnibox.
  const qInput = document.getElementById("global-q");
  const pop = document.getElementById("search-pop");
  let sTimer = null;
  qInput.addEventListener("input", () => {
    clearTimeout(sTimer);
    const val = qInput.value.trim();
    if (!val) { pop.hidden = true; return; }
    sTimer = setTimeout(async () => {
      try {
        const res = await api(`/api/search?q=${encodeURIComponent(val)}`);
        const nodes = [];
        if (res.systems.length) {
          nodes.push(h("div", { class: "sh" }, "Systems"));
          res.systems.forEach((s) => nodes.push(
            h("a", { href: `#/review/${s.id}`, onclick: () => { pop.hidden = true; } },
              h("span", null, s.name), h("span", { class: "mono faint" }, `${s.id} (${s.core})`))
          ));
        }
        if (res.games.length) {
          nodes.push(h("div", { class: "sh" }, "Captured Games"));
          res.games.forEach((g) => nodes.push(
            h("a", { href: `#/review/${g.system}?only=${g.sha1}`, onclick: () => { pop.hidden = true; } },
              h("span", null, g.name), h("span", { class: "pill " + (g.marked ? "good" : "") }, g.system))
          ));
        }
        if (!nodes.length) nodes.push(h("div", { class: "sh" }, "No matches"));
        pop.replaceChildren(...nodes);
        pop.hidden = false;
      } catch (_) {}
    }, 180);
  });
  document.getElementById("search-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const val = qInput.value.trim();
    if (val) { pop.hidden = true; location.hash = `#/capture?tab=scan&q=${encodeURIComponent(val)}`; }
  });
  document.addEventListener("click", (e) => {
    if (!e.target.closest(".search-wrap")) pop.hidden = true;
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      if (PD.lbState) closeLightbox();
      else if (!document.getElementById("modal").hidden) closeModal();
      pop.hidden = true;
    } else if (PD.lbState && (e.key === "ArrowRight" || e.key === "ArrowLeft")) {
      stepLightbox(e.key === "ArrowRight" ? 1 : -1);
    }
  });

  try {
    const cfgRes = await api("/api/config");
    PD.config = cfgRes.config;
    PD.readOnly = Boolean(cfgRes.read_only);
    PD.systems = cfgRes.systems || [];
  } catch (e) {
    toast("Startup load failed: " + e.message, true);
  }
  updateRail();
  connectSSE();
  window.addEventListener("resize", () => { if (PD.lbState) sizeLightboxImg(); });
  window.addEventListener("hashchange", route);

  // Kick off sibling probe, publish diff, and (for non-home routes) overview in the background
  // so first paint never blocks on external Liner Notes calls or full-corpus diff scans.
  PD.siblingLoading = true;
  api("/api/sibling").then((sib) => {
    PD.sibling = sib;
    updateRail();
    if (window.onPDSibling) window.onPDSibling(sib);
  }).catch(() => null).finally(() => {
    PD.siblingLoading = false;
  });
  api("/api/publish/diff").then((diff) => {
    PD.publishDiff = diff;
    updateRail();
  }).catch(() => null);
  const initHead = parseHash().parts[0] || "";
  if (initHead !== "" && initHead !== "summary") {
    api("/api/overview").then((ov) => {
      PD.overview = ov;
      updateRail();
    }).catch(() => null);
  }
  await route();
}

document.addEventListener("DOMContentLoaded", boot);
