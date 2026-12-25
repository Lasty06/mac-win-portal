import "./app.css";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";

const T: Record<string, [string, string]> = {
  login_help: ["Mac'teki MacWin Portal penceresinde yazan bağlantı kodunu girin.", "Enter the connection code shown in the MacWin Portal window on the Mac."],
  ver: ["Sürüm", "Version"], check: ["Güncelleme denetle", "Check for updates"], update: ["Güncelle", "Update"], upd_to: ["sürümüne güncelle", ": update now"], current: ["güncel", "up to date"], ready: ["hazır", "available"], updating: ["Güncelleniyor…", "Updating…"], checking: ["Denetleniyor…", "Checking…"],
  mac_ver: ["Mac'teki sürüm", "Version on the Mac"], mac_upd: ["Mac'i güncelle", "Update the Mac"], mac_done: ["Mac güncellendi, yeniden başlıyor", "The Mac was updated and is restarting"], mac_old: ["Mac için yeni sürüm hazır. Mac sekmesinden güncelleyebilirsiniz.", "A new version is available for the Mac. Update it from the Mac tab."],
  recent: ["Son bağlantılar", "Recent connections"], new_conn: ["Yeni bağlantı", "New connection"], remove: ["Listeden kaldır", "Remove from list"], last: ["Son bağlantı", "Last connected"], bye: ["Bağlantı Mac'ten kesildi.", "The Mac ended the connection."],
  addr: ["Mac'in dış IP adresi (isteğe bağlı)", "Public IP address of the Mac (optional)"], addr_help: ["Ofiste port yönlendirmesi yaptıysanız girin. Boş bırakırsanız Mac yalnızca kodla bulunur.", "Enter it if you set up port forwarding at the office. Leave it empty to find the Mac by code only."], s_on: ["Aktif", "Online"], s_off: ["Pasif", "Offline"], s_wait: ["Kontrol ediliyor", "Checking"], edit: ["Düzenle", "Edit"], advanced: ["Gelişmiş", "Advanced"], code: ["Bağlantı kodu", "Connection code"], r1: ["doğrudan", "direct"], r2: ["aktarma sunucusu", "relayed"], connect: ["Bağlan", "Connect"], disconnect: ["Bağlantıyı kes", "Disconnect"],
  screen: ["Ekran", "Screen"], devices: ["Cihazlar", "Devices"], term: ["Terminal", "Terminal"], files: ["Dosyalar", "Files"], mac: ["Mac", "Mac"],
  display: ["Monitör", "Display"], res: ["Çözünürlük", "Resolution"], fps: ["Kare hızı", "Frame rate"], quality: ["Kalite", "Quality"], native: ["Tam çözünürlük", "Native"],
  q_low: ["Düşük kalite", "Low quality"], q_mid: ["Orta kalite", "Medium quality"], q_high: ["Yüksek kalite", "High quality"],
  swap: ["Ctrl tuşu ⌘ olsun", "Use Ctrl as ⌘"], full: ["Tam ekran", "Full screen"], mission: ["Mission Control", "Mission Control"],
  home_devices: ["Bu bilgisayardaki cihazlar", "Devices on this PC"], project: ["Proje", "Project"], folder: ["Mac'teki klasör", "Folder on the Mac"], find: ["Bul", "Find"],
  config: ["Yapılandırma", "Configuration"], run: ["Derle ve çalıştır", "Build and run"], cancel: ["Derlemeyi iptal et", "Cancel build"],
  filter: ["Log filtresi, ör. uygulama adı", "Log filter, e.g. app name"], syslog_on: ["Cihaz logunu başlat", "Start device log"], syslog_off: ["Cihaz logunu durdur", "Stop device log"],
  shot: ["Ekran görüntüsü", "Screenshot"], crash: ["Çökme kayıtları", "Crash logs"], clear: ["Temizle", "Clear"],
  newterm: ["Yeni terminal", "New terminal"], up: ["Üst klasör", "Parent folder"], upload: ["Dosya gönder", "Send files"], opendl: ["İndirilenleri aç", "Open downloads"],
  drop: ["Bu klasöre göndermek için dosyaları buraya sürükleyin.", "Drag files here to send them to this folder."], download: ["İndir", "Download"], empty: ["Bu klasör boş.", "This folder is empty."],
  p_xcode: ["Xcode'u aç", "Open Xcode"], p_sim: ["Simulator'ı aç", "Open Simulator"], p_lock: ["Kilitle", "Lock"], p_disp: ["Ekranı kapat", "Turn display off"],
  p_restart: ["Yeniden başlat", "Restart"], p_shutdown: ["Kapat", "Shut down"],
  c_restart: ["Mac yeniden başlatılsın mı? FileVault açıksa biri parolayı girene kadar bağlanamayabilirsiniz.", "Restart the Mac? With FileVault on, you may not be able to connect until someone enters the password."],
  c_shutdown: ["Mac kapatılsın mı? Uzaktan geri açamazsınız.", "Shut down the Mac? You cannot turn it back on remotely."],
  connecting: ["Bağlanıyor…", "Connecting…"], retry: ["Yeniden bağlanılıyor…", "Reconnecting…"], connected: ["Bağlı", "Connected"],
  no_dev: ["Cihaz yok. iPhone'u USB ile bağlayıp “Güven”e dokunun.", "No devices. Connect an iPhone over USB and tap Trust."],
  no_proj: ["Proje bulunamadı", "No projects found"], wait_video: ["Görüntü bekleniyor…", "Waiting for video…"],
  s_build: ["Mac'te derleniyor", "Building on the Mac"], s_transfer: ["Bu bilgisayara aktarılıyor", "Transferring to this PC"], s_install: ["Cihaza kuruluyor", "Installing on device"], s_launch: ["Başlatılıyor", "Launching"], s_running: ["Uygulama cihazda çalışıyor", "The app is running on the device"],
  need_all: ["Önce cihaz, proje ve scheme seçin.", "Choose a device, project and scheme first."],
  no_input: ["Mac'te Erişilebilirlik izni yok; klavye ve fare çalışmaz.", "Accessibility permission is missing on the Mac; keyboard and mouse will not work."],
  cpu: ["İşlemci", "CPU"], mem: ["Bellek", "Memory"], disk: ["Boş disk", "Free disk"], uptime: ["Açık kalma süresi", "Uptime"], sent: ["Gönderildi", "Sent"], host: ["Bilgisayar", "Computer"],
};
type Obj = Record<string, any>;
const $ = <E extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as E;
const val = (id: string) => $<HTMLInputElement | HTMLSelectElement>(id).value;
const el = (tag: string, cls = "", text = "") => { const e = document.createElement(tag); e.className = cls; e.textContent = text; return e; };
let cfg: Obj = {};
const t = (k: string) => T[k]?.[cfg.lang === "en" ? 1 : 0] ?? k;

// ---------- bağlantı ----------
const ws = new WebSocket(`ws://${location.host}/ws${location.search}`);
ws.binaryType = "arraybuffer";
const mac = (o: Obj) => { if (ws.readyState === 1) ws.send("R" + JSON.stringify(o)); };
const local = (o: Obj) => { if (ws.readyState === 1) ws.send("L" + JSON.stringify(o)); };
const save = () => local({ t: "save", config: cfg });
let want = false, up = false, rtt = 0, route = 0, tab = "", retry = 0;
let version = "", latest: Obj = {}, busy = "", macVer = "", macBusy = false, restarting = false;
ws.onclose = () => { if (restarting) window.close(); document.body.replaceChildren(el("p", "hint", "MacWin Portal kapandı. / MacWin Portal has closed.")); };
ws.onmessage = (e) => {
  if (typeof e.data !== "string") return binary(new Uint8Array(e.data));
  const m = JSON.parse(e.data.slice(1));
  (e.data[0] === "L" ? onLocal : onMac)(m);
};

function note(ok: boolean, msg: string) {
  const d = el("div", ok ? "" : "bad", msg);
  $("notes").append(d);
  setTimeout(() => d.remove(), ok ? 5000 : 12000);
}
function status(s: string) { $("status").textContent = s; $("conn").className = up ? "dot on" : "dot"; }
// Mac'lerin durumu: undefined kontrol ediliyor, true aktif, false pasif
const alive: Record<string, boolean | undefined> = {}, asking = new Set<string>();
function probeAll() {
  if ($("login").hidden || document.hidden) return;
  for (const r of cfg.recents ?? []) if (!asking.has(r.code)) { asking.add(r.code); local({ t: "probe", code: r.code, addr: r.addr ?? "" }); }
}
setInterval(probeAll, 20000);
document.addEventListener("visibilitychange", probeAll);
function showAlive() {
  document.querySelectorAll<HTMLElement>("#recents .st").forEach((s) => {
    const v = alive[s.dataset.code!];
    s.replaceChildren(el("span", v === undefined ? "dot" : v ? "dot on" : "dot off"), t(v === undefined ? "s_wait" : v ? "s_on" : "s_off"));
  });
}
function toLogin(msg = "") {
  want = up = false; clearTimeout(retry);
  $("login-msg").textContent = msg; $("login-msg").className = msg ? "bad" : "";
  $("app").hidden = true; $("login").hidden = false;
  for (const k in alive) delete alive[k];
  showRecents(); probeAll();
}
function showRecents() {
  $("recent").hidden = !cfg.recents?.length;
  $("recents").replaceChildren(...(cfg.recents ?? []).map((r: Obj) => {
    const li = el("li"), b = el("button", "dev", r.host), x = el("button", "", "×");
    if (r.at) b.append(el("small", "", `${t("last")}: ${new Date(r.at).toLocaleString(cfg.lang, { dateStyle: "medium", timeStyle: "short" })}`));
    const s = el("span", "st"), g = el("button", "", "✎"); s.dataset.code = r.code; b.append(s);
    (b as HTMLButtonElement).type = (x as HTMLButtonElement).type = (g as HTMLButtonElement).type = "button";
    g.title = t("edit"); g.setAttribute("aria-label", `${t("edit")}: ${r.host}`);
    g.onclick = () => { $<HTMLInputElement>("code").value = r.code; $<HTMLInputElement>("addr").value = r.addr ?? ""; $<HTMLDetailsElement>("adv").open = true; $("addr").focus(); };
    b.onclick = () => { cfg.code = r.code; cfg.addr = r.addr; connect(); };
    x.title = t("remove"); x.setAttribute("aria-label", `${t("remove")}: ${r.host}`);
    x.onclick = () => { cfg.recents = cfg.recents.filter((o: Obj) => o !== r); if (cfg.code === r.code) cfg.code = ""; save(); showRecents(); };
    li.append(b, g, x); return li;
  }));
  showAlive();
}
function remember(name: string) {
  const r = { code: cfg.code, addr: cfg.addr ?? "", host: name.replace(/\.local$/, "") || "Mac", at: Date.now() };
  cfg.recents = [r, ...cfg.recents.filter((o: Obj) => o.code !== r.code)].slice(0, 8);
  $<HTMLInputElement>("code").value = $<HTMLInputElement>("addr").value = ""; $<HTMLDetailsElement>("adv").open = false; save();
}
function connect() {
  want = true; clearTimeout(retry);
  $("login-msg").className = ""; $("login-msg").textContent = t("connecting");
  local({ t: "connect", addr: cfg.addr ?? "", code: cfg.code });
}
function onLocal(m: Obj) {
  switch (m.t) {
    case "config":
      version = m.version;
      cfg = { lang: "tr", swap: true, maxw: "1920", fps: "60", kbps: "10000", root: "~", ...m.config };
      // 0.2.1 ve öncesi tek kod saklardı; listeye taşı.
      cfg.recents ??= cfg.code ? [{ code: cfg.code, addr: cfg.addr ?? "", host: "Mac", at: 0 }] : [];
      applyConfig(); probeAll();
      break;
    case "status": asking.delete(m.code); alive[m.code] = m.ok; showAlive(); break;
    case "connected": up = true; $("login").hidden = true; $("app").hidden = false; $("login-msg").textContent = ""; status(t("connected")); break;
    case "disconnected":
      up = false; stopVideo(); resetTerms(); building(false);
      if (!want) break;
      if (m.fatal || $("app").hidden) toLogin(m.error);
      else { status(`${t("retry")} (${m.error})`); retry = window.setTimeout(connect, 2000); }
      break;
    case "latest": busy = ""; latest = m; showVersion(); break;
    case "restarting": restarting = true; break;
    case "rtt": rtt = m.ms; route = m.route; break;
    case "devices": showDevices(m.items ?? [], m.error); break;
    case "log": log(m.lines); break;
    case "stage": stage(m.stage, m.error); break;
    case "syslog_end": if (sysOn) setSys(false); break;
    case "note": note(m.ok, m.msg); break;
    case "progress": progress(m.name, m.done ? null : m.got / Math.max(1, m.size)); break;
  }
}
function progress(name: string, p: number | null) {
  $("progress").hidden = p === null;
  if (p !== null) $("progress").textContent = `${name}: %${Math.floor(p * 100)}`;
}
function onMac(m: Obj) {
  switch (m.t) {
    case "info": {
      const old = val("display");
      $("display").replaceChildren(...m.displays.map((d: Obj, i: number) => new Option(`${i + 1}: ${d.w}×${d.h}`, d.id, d.main, d.main)));
      if (m.displays.some((d: Obj) => String(d.id) === old)) $<HTMLSelectElement>("display").value = old;
      host = `${m.host}, ${m.os}`; remember(m.host);
      macVer = m.version || "?"; macBusy = false; showVersion();
      if (macOld()) note(true, t("mac_old"));
      if (!m.can_input) note(false, t("no_input"));
      show(tab || "screen", true);
      break;
    }
    case "video_config": configure(m); break;
    case "video_stopped": stopVideo(); $("stage-msg").textContent = m.error; vtimer = window.setTimeout(startVideo, 3000); break;
    case "clip": clipIn(m.text); break;
    case "term_exit": closeTerm(m.id, false); break;
    case "ls": showFiles(m); break;
    case "file_ack": { const u = ups.get(m.id); if (u) { u.acked = m.bytes; u.wake(); } break; }
    case "put_done": { const u = ups.get(m.id); ups.delete(m.id); if (u) { u.dead = true; u.wake(); } m.error ? note(false, `${m.path}: ${m.error}`) : note(true, `${t("sent")}: ${m.path}`); mac({ t: "ls", path: cwd }); break; }
    case "projects": setOptions("project", m.items.map((p: string) => [p.split("/").pop()!, p]), cfg.project); if (!m.items.length) note(false, t("no_proj")); loadSchemes(); break;
    case "schemes": if (m.project === val("project")) { setOptions("scheme", m.items.map((s: string) => [s, s]), cfg.scheme); if (m.error) note(false, m.error); } break;
    case "build_log": log([m.line]); break;
    case "build_done":
      building(false);
      if (m.ok) local({ t: "install", path: m.ipa, bundle: m.bundle, udid: runUdid }); else stage("failed", m.error);
      break;
    case "stats": showStats(m); break;
    case "updated": macBusy = false; showVersion(); m.error ? note(false, m.error) : note(true, `${t("mac_done")} (${m.version})`); break;
    case "error": macBusy = false; showVersion(); note(false, m.msg); break;
    case "bye": $("bye").click(); toLogin(t("bye")); break;
  }
}
function binary(b: Uint8Array) {
  const id = new DataView(b.buffer).getUint32(1);
  if (b[0] === 1) videoFrame(id, b[5] === 1, b.subarray(6));
  else if (b[0] === 2) terms.get(id)?.x.write(b.subarray(5));
}

// ---------- ekran ----------
const cv = $<HTMLCanvasElement>("cv"), ctx = cv.getContext("2d", { alpha: false, desynchronized: true })!, stageEl = $("stage");
let dec: VideoDecoder | null = null, vtimer = 0, lagTimer = 0, lastIn = 0, lastOut = 0, software = false;
const waiting: number[] = [];
const ackReady = () => { while (waiting.length && (!dec || dec.decodeQueueSize <= 2)) mac({ t: "video_ack", seq: waiting.shift() }); };
function startVideo() {
  clearTimeout(vtimer);
  if (!up || tab !== "screen" || document.hidden) return;
  stopVideo();
  $("stage-msg").textContent = t("wait_video");
  mac({ t: "video_start", display: +val("display"), max_w: +cfg.maxw, fps: +cfg.fps, kbps: +cfg.kbps });
  clipOut();
}
function stopVideo() {
  clearTimeout(vtimer); clearTimeout(lagTimer); waiting.length = 0;
  if (dec && dec.state !== "closed") dec.close();
  dec = null; mac({ t: "video_stop" });
}
function configure(m: Obj) {
  if (dec && dec.state !== "closed") dec.close();
  cv.width = m.w; cv.height = m.h; lastIn = lastOut = 0;
  const d: VideoDecoder = new VideoDecoder({
    output: (f) => { if (dec === d) { ctx.drawImage(f, 0, 0, cv.width, cv.height); lastOut = f.timestamp; $("stage-msg").textContent = ""; } f.close(); },
    error: (e) => { if (dec === d) { console.error(e); software = true; vtimer = window.setTimeout(startVideo, 500); } },
  });
  d.addEventListener("dequeue", ackReady);
  d.configure({ codec: m.codec, optimizeForLatency: true, hardwareAcceleration: software ? "prefer-software" : "no-preference" });
  dec = d;
}
function videoFrame(seq: number, key: boolean, data: Uint8Array) {
  if (!dec || dec.state !== "configured") return;
  dec.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: seq, data }));
  lastIn = seq; waiting.push(seq); ackReady();
  // Bazı donanım çözücüler son kareleri içeride tutar; böyle olursa yazılım çözücüye geç.
  clearTimeout(lagTimer);
  lagTimer = window.setTimeout(() => { if (!software && dec?.decodeQueueSize === 0 && lastOut < lastIn) { software = true; startVideo(); } }, 600);
}
const pos = (e: MouseEvent) => { const r = cv.getBoundingClientRect(); return { x: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), y: Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)) }; };
let mv: Obj | null = null, last = { at: 0, x: 0, y: 0, b: -1, n: 0 };
const flushMove = () => { if (mv) { mac({ t: "move", ...mv }); mv = null; } };
cv.addEventListener("pointermove", (e) => { if (!mv) requestAnimationFrame(flushMove); mv = pos(e); });
cv.addEventListener("pointerdown", (e) => { // preventDefault yok: mousedown'ı susturur
  stageEl.focus(); cv.setPointerCapture(e.pointerId); flushCtrl();
});
// mousedown/up: aynı anda birden çok düğmeyi de bildirir.
cv.addEventListener("mousedown", (e) => {
  e.preventDefault();
  const near = Math.hypot(e.clientX - last.x, e.clientY - last.y) < 6 && e.timeStamp - last.at < 450 && e.button === last.b;
  last = { at: e.timeStamp, x: e.clientX, y: e.clientY, b: e.button, n: near ? last.n + 1 : 1 };
  flushMove(); if (e.button < 3) mac({ t: "button", ...pos(e), button: e.button, down: true, clicks: last.n, mods: mods(e) });
});
cv.addEventListener("mouseup", (e) => { flushMove(); if (e.button < 3) mac({ t: "button", ...pos(e), button: e.button, down: false, clicks: last.n, mods: mods(e) }); });
cv.addEventListener("contextmenu", (e) => e.preventDefault());
cv.addEventListener("wheel", (e) => { e.preventDefault(); const k = e.deltaMode === 1 ? 30 : 1; mac({ t: "wheel", dx: e.deltaX * k, dy: e.deltaY * k, mods: mods(e) }); }, { passive: false });

function mods(e: KeyboardEvent | MouseEvent) {
  const gr = e.getModifierState("AltGraph"), c = e.ctrlKey && !gr, w = e.metaKey;
  return { shift: e.shiftKey, alt: e.altKey && !gr, ctrl: cfg.swap ? w : c, cmd: cfg.swap ? c : w, caps: e.getModifierState("CapsLock") };
}
function code(c: string) {
  if (!cfg.swap) return c;
  return c.startsWith("Control") ? c.replace("Control", "Meta") : c.startsWith("Meta") ? c.replace("Meta", "Control") : c;
}
// Türkçe klavyede AltGr, Windows'ta önce sahte bir sol Ctrl üretir. Ctrl'ü kısa süre beklet, AltGr gelirse yut.
let ctrlWait: Obj | null = null, ctrlTimer = 0, ctrlDown = false;
function flushCtrl() { clearTimeout(ctrlTimer); if (ctrlWait) { mac(ctrlWait); ctrlWait = null; ctrlDown = true; } }
function key(e: KeyboardEvent, down: boolean) {
  e.preventDefault(); e.stopPropagation();
  const gr = e.key === "AltGraph" || (e.code === "AltRight" && e.getModifierState("AltGraph"));
  if (gr) { clearTimeout(ctrlTimer); ctrlWait = null; return; }
  const m = mods(e), msg: Obj = { t: "key", code: code(e.code), down, mods: m };
  if (e.code === "ControlLeft") {
    if (down) { if (!e.repeat && !ctrlDown) { ctrlWait = msg; clearTimeout(ctrlTimer); ctrlTimer = window.setTimeout(flushCtrl, 40); } return; }
    flushCtrl(); if (!ctrlDown) return; ctrlDown = false;
  } else flushCtrl();
  if ([...e.key].length === 1 && !m.cmd && !m.ctrl && !m.alt) msg.text = e.key;
  if (down && m.cmd && e.code === "KeyV") { clipOut().then(() => mac(msg)); return; }
  mac(msg);
}
stageEl.addEventListener("keydown", (e) => key(e, true));
stageEl.addEventListener("keyup", (e) => key(e, false));
stageEl.addEventListener("blur", () => { clearTimeout(ctrlTimer); ctrlWait = null; ctrlDown = false; mac({ t: "release_all" }); });
document.querySelectorAll<HTMLElement>("[data-combo]").forEach((b) => b.onclick = () => {
  const m = b.dataset.combo === "mission";
  const [mk, k, ms] = m ? ["ControlLeft", "ArrowUp", { ctrl: true }] : ["MetaLeft", b.dataset.combo!, { cmd: true }];
  mac({ t: "key", code: mk, down: true, mods: ms }); mac({ t: "key", code: k, down: true, mods: ms });
  mac({ t: "key", code: k, down: false, mods: ms }); mac({ t: "key", code: mk, down: false }); stageEl.focus();
});
$("full").onclick = async () => { await stageEl.requestFullscreen(); await (navigator as any).keyboard?.lock?.(); stageEl.focus(); };
document.addEventListener("visibilitychange", () => { if (document.hidden) stopVideo(); else startVideo(); });

// ---------- pano ----------
let clip = "", clipPending = false;
async function clipOut() {
  if (!up || !document.hasFocus()) return;
  try {
    if (clipPending) { await navigator.clipboard.writeText(clip); clipPending = false; return; }
    const s = await navigator.clipboard.readText();
    if (s && s !== clip) { clip = s; mac({ t: "clip", text: s }); }
  } catch { /* pano izni yok veya içerik metin değil */ }
}
async function clipIn(s: string) {
  if (s === clip) return;
  clip = s; clipPending = true;
  if (document.hasFocus()) try { await navigator.clipboard.writeText(s); clipPending = false; } catch { /* odak gelince yeniden denenir */ }
}
window.addEventListener("focus", () => clipOut());

// ---------- cihazlar ----------
let devs: Obj[] = [], udid = "", runUdid = "", sysOn = false;
const STAGES = ["build", "transfer", "install", "launch"];
function showDevices(items: Obj[], error?: string) {
  devs = items;
  if (!devs.some((d) => d.Udid === udid)) udid = devs[0]?.Udid ?? "";
  const list = devs.map((d) => {
    const b = el("button", "dev" + (d.Udid === udid ? " on" : ""), d.ProductType);
    b.append(el("small", "", `iOS ${d.ProductVersion}, ${d.Udid}`));
    b.onclick = () => { udid = d.Udid; showDevices(devs); };
    return b;
  });
  $("dev-list").replaceChildren(...(list.length ? list : [el("p", error ? "bad" : "", error || t("no_dev"))]));
  for (const i of ["syslog", "shot", "crash"]) $<HTMLButtonElement>(i).disabled = !udid;
}
function log(lines: string[]) {
  const p = $("log"), end = p.scrollHeight - p.scrollTop - p.clientHeight < 40;
  p.append(lines.join("\n") + "\n");
  while (p.childNodes.length > 3000) p.firstChild!.remove();
  if (end) p.scrollTop = p.scrollHeight;
}
function setOptions(id: string, o: [string, string][], sel?: string) {
  $(id).replaceChildren(...o.map(([n, v]) => new Option(n, v, false, v === sel)));
}
function loadSchemes() { setOptions("scheme", []); if (val("project")) mac({ t: "schemes", project: val("project") }); }
$("find").onsubmit = (e) => { e.preventDefault(); cfg.root = val("root"); save(); mac({ t: "projects", path: cfg.root }); };
$("project").onchange = loadSchemes;
function building(on: boolean) { $("cancel").hidden = !on; $<HTMLButtonElement>("run").disabled = on; }
function stage(s: string, error = "") {
  const i = s === "running" ? STAGES.length : STAGES.indexOf(s);
  if (i >= 0) {
    $("stages").replaceChildren(...STAGES.map((x, j) => el("li", j < i ? "ok" : j === i ? "now" : "", t("s_" + x))));
    $("run-msg").className = ""; $("run-msg").textContent = s === "running" ? t("s_running") : "";
  }
  if (s === "failed") { $("run-msg").className = "bad"; $("run-msg").textContent = error; }
  $<HTMLButtonElement>("run").disabled = i >= 0 && i < STAGES.length;
}
$("run").onclick = () => {
  const [project, scheme, config] = [val("project"), val("scheme"), val("config")];
  if (!udid || !project || !scheme) return note(false, t("need_all"));
  Object.assign(cfg, { project, scheme }); save(); runUdid = udid;
  $("log").textContent = ""; stage("build"); building(true);
  mac({ t: "build", project, scheme, config });
};
$("cancel").onclick = () => mac({ t: "build_cancel" });
$("clear").onclick = () => { $("log").textContent = ""; };
function setSys(on: boolean) { sysOn = on; $("syslog").textContent = t(on ? "syslog_off" : "syslog_on"); }
$("syslog").onclick = () => { setSys(!sysOn); local({ t: "syslog", udid, on: sysOn, filter: val("filter") }); };
$("filter").onchange = () => { if (sysOn) local({ t: "syslog", udid, on: true, filter: val("filter") }); };
$("shot").onclick = () => local({ t: "screenshot", udid });
$("crash").onclick = () => local({ t: "crashes", udid });

// ---------- terminal ----------
const terms = new Map<number, { x: Terminal; fit: FitAddon; box: HTMLElement; btn: HTMLElement }>();
let termId = 0, cur = 0;
function newTerm() {
  const id = ++termId, box = el("div"), x = new Terminal({ fontFamily: '"Cascadia Mono", Consolas, monospace', fontSize: 14, cursorBlink: true }), fit = new FitAddon();
  x.loadAddon(fit); $("terms").append(box); x.open(box);
  const btn = el("button", "", String(id)); btn.onclick = () => pickTerm(id); $("tabs").append(btn);
  terms.set(id, { x, fit, box, btn });
  pickTerm(id);
  mac({ t: "term_open", id, cols: x.cols, rows: x.rows });
  x.onData((data) => mac({ t: "term_input", id, data }));
  x.onResize(({ cols, rows }) => mac({ t: "term_resize", id, cols, rows }));
  x.attachCustomKeyEventHandler((e) => {
    // Seçim varken Ctrl+C kopyalar, yoksa Mac'e kesme sinyali gider. Yapıştırma: Ctrl+V.
    if (e.type !== "keydown" || !e.ctrlKey || e.altKey) return true;
    if (e.code === "KeyC" && x.hasSelection()) { navigator.clipboard.writeText(x.getSelection()); x.clearSelection(); return false; }
    return e.code !== "KeyV";
  });
}
function pickTerm(id: number) {
  cur = id;
  for (const [i, v] of terms) { v.box.hidden = i !== id; v.btn.className = i === id ? "on" : ""; }
  const v = terms.get(id); if (v) { v.fit.fit(); v.x.focus(); }
}
function closeTerm(id: number, tell: boolean) {
  const v = terms.get(id); if (!v) return;
  if (tell) mac({ t: "term_close", id });
  v.x.dispose(); v.box.remove(); v.btn.remove(); terms.delete(id);
  if (cur === id && terms.size) pickTerm([...terms.keys()].pop()!);
}
function resetTerms() { for (const id of [...terms.keys()]) closeTerm(id, false); }
$("newterm").onclick = newTerm;
new ResizeObserver(() => { if (tab === "term") terms.get(cur)?.fit.fit(); }).observe($("terms"));

// ---------- dosyalar ----------
let cwd = "", parent: string | null = null, upId = 0;
const ups = new Map<number, { acked: number; dead: boolean; wake: () => void }>();
const size = (n: number) => { let i = 0; while (n >= 1000 && i < 4) { n /= 1000; i++; } return `${n.toLocaleString(cfg.lang, { maximumFractionDigits: 1 })} ${["B", "KB", "MB", "GB", "TB"][i]}`; };
const join = (n: string) => (cwd.endsWith("/") ? cwd : cwd + "/") + n;
function showFiles(m: Obj) {
  cwd = m.path; parent = m.parent; $<HTMLInputElement>("path").value = cwd;
  const rows = m.entries.map((e: Obj) => {
    const li = el("li");
    if (e.dir) { const b = el("button", "d", e.name + "/"); b.onclick = () => mac({ t: "ls", path: join(e.name) }); li.append(b); }
    else { const b = el("button", "", t("download")); b.onclick = () => local({ t: "download", path: join(e.name) }); li.append(el("span", "n", e.name), el("span", "s", size(e.size)), b); }
    return li;
  });
  $("list").replaceChildren(...(rows.length ? rows : [el("li", "", t("empty"))]));
}
async function send(files: Iterable<File>) {
  const dir = cwd;
  for (const f of files) {
    if (!up) return;
    const id = ++upId, u = { acked: 0, dead: false, wake: () => {} };
    ups.set(id, u);
    mac({ t: "put_start", id, dir, name: f.name });
    try {
      for (let at = 0; at < f.size && !u.dead && up;) {
        const b = new Uint8Array(await f.slice(at, at + 32768).arrayBuffer());
        while (at - u.acked >= 1 << 20 && !u.dead && up) await new Promise<void>((r) => { u.wake = r; setTimeout(r, 1000); });
        const p = new Uint8Array(b.length + 5); p[0] = 3; new DataView(p.buffer).setUint32(1, id); p.set(b, 5);
        ws.send(p); at += b.length; progress(f.name, at / f.size);
      }
      if (!u.dead) mac({ t: "put_end", id });
    } catch (e) { mac({ t: "file_cancel", id }); note(false, `${f.name}: ${e}`); }
    progress("", null);
  }
}
$("up").onclick = () => { if (parent) mac({ t: "ls", path: parent }); };
$("cd").onsubmit = (e) => { e.preventDefault(); mac({ t: "ls", path: val("path") }); };
$("upload").onclick = () => $("pick").click();
$("pick").onchange = () => { const p = $<HTMLInputElement>("pick"); send([...p.files!]).then(() => { p.value = ""; }); };
$("opendl").onclick = () => local({ t: "open_downloads" });
window.addEventListener("dragover", (e) => { e.preventDefault(); $("files").classList.add("over"); });
window.addEventListener("dragleave", () => $("files").classList.remove("over"));
window.addEventListener("drop", (e) => { e.preventDefault(); $("files").classList.remove("over"); if (tab === "files" && e.dataTransfer) send([...e.dataTransfer.files]); });

// ---------- Mac durumu ----------
let host = "";
function showStats(m: Obj) {
  status(`${t("connected")}${route ? ` (${t("r" + route)})` : ""}, ${rtt} ms${m.kbps ? `, ${(m.kbps / 1000).toFixed(1)} Mbps` : ""}`);
  const h = Math.floor(m.uptime / 3600);
  const rows = [[t("host"), host], [t("cpu"), `%${m.cpu.toFixed(0)}`], [t("mem"), `${size(m.mem_used)} / ${size(m.mem_total)}`], [t("disk"), `${size(m.disk_free)} / ${size(m.disk_total)}`],
    [t("uptime"), cfg.lang === "en" ? `${Math.floor(h / 24)} d ${h % 24} h` : `${Math.floor(h / 24)} gün ${h % 24} saat`]];
  $("stats").replaceChildren(...rows.flatMap(([a, b]) => [el("dt", "", a), el("dd", "", b)]));
}
document.querySelectorAll<HTMLElement>("[data-power]").forEach((b) => b.onclick = () => {
  const a = b.dataset.power!;
  if ((a === "restart" || a === "shutdown") && !confirm(t("c_" + a))) return;
  mac({ t: "power", action: a });
});

// ---------- sürüm ----------
const newer = (a: string, b: string) => { const [x, y] = [a, b].map((v) => v.split(".").map(Number)); for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i]; return false; };
const macOld = () => /^\d+\.\d+\.\d+$/.test(macVer) && !!latest.version && newer(latest.version, macVer);
function showVersion() {
  $("ver").textContent = `${t("ver")} ${version}` + (busy ? `, ${t(busy)}` : latest.error ? `, ${latest.error}` : latest.newer ? `, ${latest.version} ${t("ready")}` : latest.version ? `, ${t("current")}` : "");
  $("upd").textContent = t(latest.newer ? "update" : "check"); $("upd").className = latest.newer ? "primary" : "";
  $("updtop").hidden = !latest.newer; $("updtop").textContent = `${latest.version} ${t("upd_to")}`;
  $("macver").textContent = `${t("mac_ver")}: ${macVer}` + (macBusy ? `, ${t("updating")}` : macOld() ? `, ${latest.version} ${t("ready")}` : latest.version && macVer !== "?" ? `, ${t("current")}` : "");
  $("macupd").textContent = t("mac_upd"); $("macupd").hidden = !macOld();
  for (const i of ["upd", "updtop"]) $<HTMLButtonElement>(i).disabled = !!busy;
  $<HTMLButtonElement>("macupd").disabled = macBusy;
}
const updateSelf = () => { busy = latest.newer ? "updating" : "checking"; local({ t: latest.newer ? "update" : "check_update" }); showVersion(); };
$("upd").onclick = updateSelf; $("updtop").onclick = updateSelf;
$("macupd").onclick = () => { macBusy = true; mac({ t: "update" }); showVersion(); };

// ---------- genel ----------
function show(name: string, force = false) {
  if (name === tab && !force) return;
  const was = tab; tab = name;
  document.querySelectorAll<HTMLElement>("section").forEach((s) => { s.hidden = s.id !== name; });
  document.querySelectorAll<HTMLElement>("[data-tab]").forEach((b) => b.classList.toggle("on", b.dataset.tab === name));
  if (name === "screen") { startVideo(); stageEl.focus(); } else if (was === "screen") stopVideo();
  if (name === "term") { if (terms.size) pickTerm(cur); else newTerm(); }
  if (name === "files") mac({ t: "ls", path: cwd || "~" });
  if (name === "devices" && !val("project")) mac({ t: "projects", path: cfg.root });
}
function applyConfig() {
  document.documentElement.lang = cfg.lang;
  document.querySelectorAll<HTMLElement>("[data-i]").forEach((e) => { e.textContent = t(e.dataset.i!); });
  document.querySelectorAll<HTMLElement>("[data-a]").forEach((e) => { e.title = t(e.dataset.a!); e.setAttribute("aria-label", t(e.dataset.a!)); });
  document.querySelectorAll<HTMLInputElement>("[data-p]").forEach((e) => { e.placeholder = t(e.dataset.p!); e.setAttribute("aria-label", t(e.dataset.p!)); });
  for (const i of ["maxw", "fps", "kbps", "lang", "root"]) $<HTMLInputElement>(i).value = cfg[i];
  $<HTMLInputElement>("swap").checked = cfg.swap;
   showRecents();
  setSys(sysOn); showDevices(devs); showVersion();
}
for (const i of ["maxw", "fps", "kbps"]) $(i).onchange = () => { cfg[i] = val(i); save(); startVideo(); };
$("display").onchange = startVideo;
$("swap").onchange = () => { cfg.swap = $<HTMLInputElement>("swap").checked; save(); };
$("lang").onchange = () => { cfg.lang = val("lang"); save(); applyConfig(); };
document.querySelectorAll<HTMLElement>("[data-tab]").forEach((b) => b.onclick = () => show(b.dataset.tab!));
$("connect").onsubmit = (e) => { e.preventDefault(); cfg.addr = val("addr").trim(); cfg.code = val("code").trim(); connect(); };
$("bye").onclick = () => { stopVideo(); resetTerms(); local({ t: "disconnect" }); toLogin(); };
