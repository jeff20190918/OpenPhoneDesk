"use strict";

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const enc = encodeURIComponent;
// Locale for dates and numbers, following the UI language (LANG comes from i18n.js)
const LOCALE = LANG === "pt" ? "pt-BR" : LANG === "en" ? "en-US" : LANG;

const state = {
  devices: [],
  udid: null,
  view: "overview",
  items: [],        // full photo list for current device
  filtered: [],
  filter: "all",
  selected: new Set(),
  lastClicked: null,
  rendered: 0,
  photosLoadedFor: null,
  jobs: new Map(),  // id -> job (photo export + ipsw downloads)
  music: null,
  musicFor: null,
  musicTab: "tracks",
  musicSort: loadPref("mu-sort", "title-asc"),
  musicSelected: new Set(),
  musicLastClicked: null,
  musicJob: null,
  musicUploadInProgress: false,
  musicJobStarted: 0,
  musicPollFailures: 0,
  musicConfirmAsked: null,
  musicConfirmPending: null,
  musicJobSelection: null,
  musicPlaylistEditing: null,
  musicPlaylistTrackIds: new Set(),
  updateLogLen: 0,
  canDeletePhotos: true,  // from /api/defaults: deleting photos goes through Windows (PTP)
  wifiReconnectUDID: null,
  lastWifiScanAt: 0,
  storageDetails: new Map(),
  storageLoading: new Set(),
  liveBattery: new Map(),
  batteryPending: new Set(),
  appVersion: null,
};
const IS_MAC = /Mac/.test(navigator.platform);
const LATEST_RELEASE_API = "https://api.github.com/repos/jeff20190918/OpenPhoneDesk/releases/latest";
const RELEASES_URL = "https://github.com/jeff20190918/OpenPhoneDesk/releases";

async function api(path, opts = {}) {
  const init = { ...opts };
  if (opts.json !== undefined) {
    init.method = init.method || "POST";
    init.headers = { "Content-Type": "application/json" };
    init.body = JSON.stringify(opts.json);
  }
  const r = await fetch(path, init);
  if (!r.ok) {
    let msg = r.statusText;
    try { msg = (await r.json()).detail || msg; } catch {}
    throw new Error(localizeApiError(msg));
  }
  return r.json();
}

function localizeApiError(message) {
  if (LANG !== "zh-TW") return message;
  if (/ConnectionTerminatedError|peer closed connection without sending TLS close_notify|device socket io failed/i.test(message))
    return t("The iPhone's Wi-Fi service connection was interrupted. Wake the iPhone and reload.");
  if (/^Internal Server Error$/i.test(message))
    return t("The iPhone's Wi-Fi service connection failed. Reload and try again.");
  return message;
}

function fmtBytes(n) {
  if (!n && n !== 0) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < u.length - 1) { n /= 1000; i++; }
  return `${n.toFixed(n >= 100 || i === 0 ? 0 : 1)} ${u[i]}`;
}

function uploadMusicFiles(form, fileCount) {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", `/api/devices/${enc(state.udid)}/music/add`);
    xhr.upload.onprogress = (event) => {
      const percent = event.lengthComputable ? Math.min(100, Math.floor(event.loaded / event.total * 100)) : null;
      const progress = percent == null ? "" : ` · ${percent}%`;
      const bytes = event.lengthComputable ? ` · ${fmtBytes(event.loaded)} / ${fmtBytes(event.total)}` : "";
      $("#mu-job").hidden = false;
      $("#mu-job").textContent = t("正在傳送 {v0} 首音樂檔到電腦{v1}{v2}；完成後才開始 iPhone 曲庫作業。", {v0: (fileCount), v1: (progress), v2: (bytes)});
    };
    xhr.onload = () => {
      let data;
      try { data = JSON.parse(xhr.responseText); }
      catch { reject(new Error(t("音樂上傳沒有收到有效回應。"))); return; }
      if (xhr.status < 200 || xhr.status >= 300) { reject(new Error(data.detail || xhr.statusText)); return; }
      resolve(data);
    };
    xhr.onerror = () => reject(new Error(t("音樂檔傳送失敗，請檢查本機程式是否仍在執行。")));
    xhr.onabort = () => reject(new Error(t("音樂檔傳送已中止。")));
    xhr.send(form);
  });
}
const MONTH_FMT = new Intl.DateTimeFormat(LOCALE, { month: "long", year: "numeric" });
const itemTime = (it) => (it.btime || it.mtime) * 1000;
const monthLabel = (k) => { const [y, m] = k.split("-").map(Number); return MONTH_FMT.format(new Date(y, m - 1, 1)); };
const current = () => state.devices.find((d) => d.udid === state.udid);
const itemBytes = (it) => it.size + (it.live_size || 0);
function fmtEta(sec) {
  if (!isFinite(sec) || sec <= 0) return "";
  if (sec < 60) return t("{n} s left", { n: Math.ceil(sec) });
  if (sec < 3600) return t("{n} min left", { n: Math.ceil(sec / 60) });
  return t("{h} h {m} min left", { h: Math.floor(sec / 3600), m: Math.ceil((sec % 3600) / 60) });
}

// App-own confirmation dialog. window.confirm() is not used: once the user ticks "don't let this page
// create more dialogs", Edge/Chrome make it return false silently and the button seems dead.
function ask(title, body, okLabel = t("Continue"), danger = false) {
  const dlg = $("#dlg-ask");
  $("#ask-title").textContent = title;
  $("#ask-body").textContent = body;
  const ok = $("#ask-ok");
  ok.textContent = okLabel;
  ok.className = "btn " + (danger ? "danger-solid" : "primary");
  dlg.returnValue = "";
  dlg.showModal();
  return new Promise((resolve) => { dlg.onclose = () => resolve(dlg.returnValue === "ok"); });
}

function toast(msg, isError = true) {
  const el = document.createElement("div");
  el.className = "tjob";
  el.innerHTML = `<div class="t"><span></span></div>`;
  el.querySelector("span").textContent = msg;
  if (isError) el.style.borderColor = "var(--danger)";
  $("#tray").hidden = false;
  $("#tray").prepend(el);
  setTimeout(() => { el.remove(); if (!$("#tray").children.length) $("#tray").hidden = true; }, 6000);
}

/* ---------------- devices ---------------- */

let deviceRefreshPromise = null;
let pendingWifiScan = false;
async function refreshDevices(wifi = false) {
  if (deviceRefreshPromise) {
    if (wifi) pendingWifiScan = true;
    return deviceRefreshPromise;
  }
  deviceRefreshPromise = refreshDevicesOnce(wifi);
  try {
    return await deviceRefreshPromise;
  } finally {
    deviceRefreshPromise = null;
    if (pendingWifiScan) {
      pendingWifiScan = false;
      queueMicrotask(() => refreshDevices(true));
    }
  }
}

async function refreshDevicesOnce(wifi = false) {
  const btn = $("#btn-refresh");
  const previous = state.devices;
  const previousTarget = state.wifiReconnectUDID
    ? previous.find((d) => d.udid === state.wifiReconnectUDID)
    : previous.find((d) => d.connection === "USB" && d.wifi_enabled === true);
  if (previousTarget?.connection === "USB" && previousTarget.wifi_enabled === true) {
    state.wifiReconnectUDID = previousTarget.udid;
  }
  const targetWasUsb = previousTarget?.connection === "USB" && !previousTarget.error;
  const targetMissing = state.wifiReconnectUDID
    && !previous.some((d) => d.udid === state.wifiReconnectUDID && !d.error);
  const retryWifi = targetMissing && Date.now() - state.lastWifiScanAt >= 12000;
  wifi = wifi || !!retryWifi;
  if (wifi) state.lastWifiScanAt = Date.now();
  if (wifi) btn.classList.add("spin");
  try {
    state.devices = await api(`/api/devices${wifi ? "?wifi=true" : ""}`);
    const enabledUsb = state.devices.find((d) => d.connection === "USB" && d.wifi_enabled === true);
    if (!state.wifiReconnectUDID && enabledUsb) state.wifiReconnectUDID = enabledUsb.udid;
    if (!wifi && targetWasUsb && state.wifiReconnectUDID
        && !state.devices.some((d) => d.udid === state.wifiReconnectUDID)) {
      state.lastWifiScanAt = Date.now();
      state.devices = await api("/api/devices?wifi=true");
    }
    const connectedWifi = state.devices.find((d) => d.connection === "WiFi" && !d.error);
    if (connectedWifi && !state.wifiReconnectUDID) state.wifiReconnectUDID = connectedWifi.udid;
    $("#device-hint").innerHTML = t("Connect the iPhone via USB and tap <b>Trust</b>.");
  } catch (e) {
    state.devices = previous;
    $("#device-hint").textContent = e.message;
  } finally {
    btn.classList.remove("spin");
  }
  // devices in Recovery / DFU / Restore don't show up in usbmux: MobileDevice.dll reports them
  try {
    const m = await api("/api/modes");
    for (const md of m.devices) {
      if (md.state !== "normal") state.devices.push({ ...md, udid: `ecid:${md.ecid}`, mode: md.state, connection: "USB" });
    }
  } catch {}
  renderDevices();
}

const MODE_LABEL = {
  recovery: t("Recovery mode"), dfu: t("DFU mode"), restore: t("Restore mode"), unknown: t("Unknown"),
};
const USB_ICON = '<svg viewBox="0 0 24 24" width="18" height="18"><path d="M12 2v14m0 0-3-3m3 3 3-3M7 20h10" stroke="currentColor" stroke-width="1.8" fill="none" stroke-linecap="round"/></svg>';
const WIFI_ICON = '<svg viewBox="0 0 24 24" width="18" height="18"><path d="M2 9a15 15 0 0 1 20 0M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0" stroke="currentColor" stroke-width="1.8" fill="none" stroke-linecap="round"/><circle cx="12" cy="19.5" r="1.3" fill="currentColor"/></svg>';

function renderDevices() {
  let followed = false;
  if (state.udid && !current() && state.ecid) {
    // same phone in another boot state (normal <-> recovery/dfu): keep it selected
    const same = state.devices.find((d) => !d.error && d.ecid != null && String(d.ecid) === state.ecid);
    if (same) {
      state.udid = same.udid;
      state.items = []; state.filtered = []; state.selected.clear(); state.photosLoadedFor = null;
      followed = true;
    }
  }

  const ul = $("#device-list");
  ul.innerHTML = "";
  for (const d of state.devices) {
    const li = document.createElement("li");
    li.className = d.udid === state.udid ? "active" : "";
    li.innerHTML = `${d.connection === "USB" ? USB_ICON : WIFI_ICON}<div><div class="dname"></div><div class="meta muted"></div><div class="err"></div></div>`;
    if (d.mode) {
      li.querySelector(".dname").textContent = d.product_type || "iPhone";
      li.querySelector(".meta").textContent = "USB";
      li.querySelector(".meta").insertAdjacentHTML("afterbegin", `<span class="mode-tag"></span> `);
      li.querySelector(".mode-tag").textContent = MODE_LABEL[d.mode] || d.mode;
    } else {
      li.querySelector(".dname").textContent = d.name || d.udid.slice(0, 12) + "…";
      if (d.error) li.querySelector(".err").textContent = d.error;
      else li.querySelector(".meta").textContent = `iOS ${d.ios} · ${d.connection === "USB" ? "USB" : "Wi-Fi"}`;
    }
    li.onclick = () => selectDevice(d.udid);
    ul.appendChild(li);
  }
  $("#device-hint").hidden = state.devices.length > 0;
  renderHero();

  if (state.udid && !current()) {  // device disconnected
    state.udid = null;
    showView();
  } else if (!state.udid) {
    const first = state.devices.find((d) => !d.error);
    if (first) selectDevice(first.udid);
  } else if (followed) {
    showView();
  } else if (current().mode) {
    renderMode();
  } else if (state.view === "overview") {
    renderOverview();
  }
}

function selectDevice(udid) {
  const d = state.devices.find((x) => x.udid === udid);
  if (!d || d.error) { renderDevices(); return; }
  if (state.udid !== udid) {
    state.udid = udid;
    state.ecid = d.ecid != null ? String(d.ecid) : null;
    state.items = []; state.filtered = []; state.selected.clear(); state.photosLoadedFor = null;
    state.icloud = { state: d.mode ? "logged_out" : "checking" };
    renderICloudBtn();
    if (!d.mode) refreshICloud();
  }
  renderDevices();
  showView();
}

/* ---------------- views ---------------- */

function showView(view = state.view) {
  state.view = view;
  $("main").classList.remove("music-active");
  renderHero();
  $$(".view").forEach((v) => (v.hidden = true));
  // during an update the device list is empty on purpose: keep showing the progress
  $("#view-update").classList.toggle("updating", state.updating);
  if (state.updating) { $("#nav").hidden = true; $("#view-update").hidden = false; return; }
  $("#nav").hidden = !state.udid || !!current()?.mode;
  if (!state.udid) { $("#view-empty").hidden = false; return; }
  if (current()?.mode) { $("#view-mode").hidden = false; renderMode(); return; }
  $$("#nav button").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
  $(`#view-${view}`).hidden = false;
  if (view === "music") $("main").classList.add("music-active");
  if (view === "overview") { renderOverview(); if (!current()?.mode) loadStorageDetails(state.udid); }
  if (view === "music") openMusic();
  if (view === "photos") openPhotos();
  if (view === "apps") openApps();
  if (view === "files") openFiles();
  if (view === "backups") openBackups();
  if (view === "live-data") openLiveData();
  if (view === "screen") openScreen(); else stopScreen();
  if (view === "update") openUpdate();
}

$$("#nav button").forEach((b) => (b.onclick = () => showView(b.dataset.view)));

/* ---------------- native Music ---------------- */

function musicTrack(id) { return state.music?.tracks?.find((x) => x.id === id); }
function toggleMusicTrack(id, range = false) {
  const rows = [...$("#mu-table tbody").rows];
  const start = rows.findIndex((row) => row.dataset.trackId === String(state.musicLastClicked));
  const end = rows.findIndex((row) => row.dataset.trackId === String(id));
  if (range && start >= 0 && end >= 0) {
    const ids = new Map((state.music?.tracks || []).map((track) => [String(track.id), track.id]));
    for (let i = Math.min(start, end); i <= Math.max(start, end); i++) {
      const trackId = ids.get(rows[i].dataset.trackId);
      if (trackId != null) state.musicSelected.add(trackId);
    }
  } else {
    state.musicSelected.has(id) ? state.musicSelected.delete(id) : state.musicSelected.add(id);
  }
  state.musicLastClicked = id;
  renderMusicSelection();
}
function renderMusic() {
  const data = state.music;
  if (!data) return;
  const tracks = data.tracks || [];
  const [sortField, sortDirection] = state.musicSort.split("-");
  const sortedTracks = [...tracks].sort((a, b) => {
    const numeric = ["year", "play_count_user", "file_size"].includes(sortField);
    const field = sortField === "title" ? "title" : sortField === "artist" ? "artist" : sortField === "album" ? "album" : sortField;
    const left = a[field] ?? "";
    const right = b[field] ?? "";
    const order = numeric
      ? (Number(left) || 0) - (Number(right) || 0)
      : String(left).localeCompare(String(right), LOCALE, { numeric: true, sensitivity: "base" });
    return order * (sortDirection === "desc" ? -1 : 1);
  });
  $("#mu-count").textContent = t("{v0} 首歌曲 · iOS 曲庫版本 {v1}", {v0: (tracks.length), v1: (data.user_version)});
  $("#mu-status").textContent = "";
  const body = $("#mu-table tbody");
  body.replaceChildren();
  for (const track of sortedTracks) {
    const tr = document.createElement("tr");
    tr.dataset.trackId = String(track.id);
    tr.tabIndex = 0;
    tr.onclick = (e) => { if (!e.target.closest("input")) toggleMusicTrack(track.id, e.shiftKey); };
    tr.onkeydown = (e) => {
      if ((e.key === " " || e.key === "Enter") && !e.target.closest("input")) { e.preventDefault(); toggleMusicTrack(track.id, e.shiftKey); }
    };
    const checkCell = document.createElement("td");
    const check = document.createElement("input");
    check.type = "checkbox"; check.checked = state.musicSelected.has(track.id);
    check.onchange = () => { check.checked ? state.musicSelected.add(track.id) : state.musicSelected.delete(track.id); state.musicLastClicked = track.id; renderMusicSelection(); };
    checkCell.append(check); tr.append(checkCell);
    for (const value of [track.title, track.artist, track.album, track.year || "—", track.play_count_user ?? 0, fmtBytes(track.file_size || 0)]) {
      const td = document.createElement("td"); td.textContent = value == null || value === "" ? "—" : String(value);
      if (typeof value === "number") td.className = "num";
      tr.append(td);
    }
    body.append(tr);
  }
  $$("#mu-table [data-mu-sort]").forEach((button) => {
    const active = button.dataset.muSort === sortField;
    const th = button.closest("th");
    th.setAttribute("aria-sort", active ? (sortDirection === "desc" ? "descending" : "ascending") : "none");
    button.querySelector(".mu-sort-arrow").textContent = active ? (sortDirection === "desc" ? " ↓" : " ↑") : "";
  });
  renderMusicSelection();
  const playlistBody = $("#mu-playlists tbody"); playlistBody.replaceChildren();
  for (const playlist of data.playlists || []) {
    const tr = document.createElement("tr");
    const name = document.createElement("td"); name.textContent = playlist.name || t("（未命名）"); tr.append(name);
    const type = document.createElement("td"); type.textContent = playlist.is_smart ? t("智慧型") : playlist.is_primary ? t("系統清單") : t("一般清單"); tr.append(type);
    const count = document.createElement("td"); count.className = "num"; count.textContent = String(playlist.members?.length ?? "—"); tr.append(count);
    const action = document.createElement("td"); action.className = "act";
    if (!playlist.is_primary && !playlist.is_smart && !playlist.is_hidden) {
      const edit = document.createElement("button"); edit.className = "btn small"; edit.textContent = t("編輯內容");
      edit.onclick = () => editMusicPlaylist(playlist); action.append(edit);
      const button = document.createElement("button"); button.className = "btn small danger"; button.textContent = t("刪除清單");
      button.onclick = () => startMusicJob(`/api/devices/${enc(state.udid)}/music/playlists/delete`, { playlist_id: playlist.id }); action.append(button);
    }
    tr.append(action); playlistBody.append(tr);
  }
  $("#mu-tracks-wrap").hidden = state.musicTab !== "tracks";
  $("#mu-playlists-wrap").hidden = state.musicTab !== "playlists";
  $("#mu-toolbar").hidden = state.musicTab !== "tracks";
  $$("#mu-tabs button").forEach((b) => { b.classList.toggle("primary", b.dataset.musicTab === state.musicTab); b.classList.toggle("ghost", b.dataset.musicTab !== state.musicTab); });
}

$("#mu-table thead").onclick = (e) => {
  const button = e.target.closest("[data-mu-sort]");
  if (!button) return;
  const [field, direction] = state.musicSort.split("-");
  state.musicSort = `${button.dataset.muSort}-${field === button.dataset.muSort && direction === "asc" ? "desc" : "asc"}`;
  savePref("mu-sort", state.musicSort);
  renderMusic();
};

function renderPlaylistEditor() {
  const query = $("#mu-pl-search").value.trim().toLocaleLowerCase();
  const list = $("#mu-pl-list"); list.replaceChildren();
  const tracks = (state.music?.tracks || []).filter((track) => !query || [track.title, track.artist, track.album].some((value) => String(value || "").toLocaleLowerCase().includes(query)));
  for (const track of tracks) {
    const label = document.createElement("label"); label.className = "music-pick-row";
    const checkbox = document.createElement("input"); checkbox.type = "checkbox"; checkbox.checked = state.musicPlaylistTrackIds.has(track.id);
    checkbox.onchange = () => { checkbox.checked ? state.musicPlaylistTrackIds.add(track.id) : state.musicPlaylistTrackIds.delete(track.id); renderPlaylistEditorCount(); };
    const text = document.createElement("span"); text.textContent = `${track.title || t("（未命名）")} · ${track.artist || "—"} · ${track.album || "—"}`;
    label.append(checkbox, text); list.append(label);
  }
  renderPlaylistEditorCount();
}

function renderPlaylistEditorCount() { $("#mu-pl-count").textContent = t("已選取 {v0} 首歌曲", {v0: (state.musicPlaylistTrackIds.size)}); }

function editMusicPlaylist(playlist) {
  state.musicPlaylistEditing = playlist;
  state.musicPlaylistTrackIds = new Set((playlist.members || []).map((member) => member.track_id).filter(Boolean));
  $("#mu-pl-name").value = playlist.name || "";
  $("#mu-pl-search").value = "";
  renderPlaylistEditor();
  $("#dlg-playlist-edit").showModal();
}

async function saveMusicPlaylistEdit() {
  const playlist = state.musicPlaylistEditing;
  if (!playlist) return;
  const name = $("#mu-pl-name").value.trim();
  if (!name) { toast(t("播放清單名稱不能空白。"), true); return; }
  $("#dlg-playlist-edit").close();
  const path = `/api/devices/${enc(state.udid)}/music/playlists/edit`;
  let plan;
  try { plan = await api(path + "/preview", { json: { playlist_id: playlist.id, name, track_ids: [...state.musicPlaylistTrackIds] } }); }
  catch (error) { toast(error.message, true); return; }
  const cancel = () => api(path + "/cancel", { json: { token: plan.transactionToken } });
  if (!plan.hasChanges) { await cancel(); await ask(t("播放清單沒有變更"), t("名稱與歌曲順序都和目前相同。"), t("關閉")); return; }
  if (!plan.canApply) {
    await cancel();
    await ask(t("無法安全套用播放清單變更"), t("{v0}\n\niPhone 未變更。", {v0: (plan.note || t("曲庫版本或資料表結構不符合目前實驗交易資格。"))}), t("知道了"));
    return;
  }
  if (!$("#mu-experimental").checked) {
    await cancel();
    await ask(t("需要啟用實驗模式"), t("播放清單內容／排序編輯目前只允許 iOS 27.3 Beta 實驗模式。請先勾選頁面上的實驗模式，再重新預覽。"), t("知道了"));
    return;
  }
  const titleFor = (id) => musicTrack(id)?.title || id;
  const details = [
    t("名稱：{v0} → {v1}", {v0: (plan.oldName), v1: (plan.newName)}),
    t("新增歌曲：{v0}{v1}", {v0: (plan.addedTrackIds?.length || 0), v1: (plan.addedTrackIds?.length ? `（${plan.addedTrackIds.slice(0, 10).map(titleFor).join("、")}）` : "")}),
    t("移除歌曲：{v0}{v1}", {v0: (plan.removedTrackIds?.length || 0), v1: (plan.removedTrackIds?.length ? `（${plan.removedTrackIds.slice(0, 10).map(titleFor).join("、")}）` : "")}),
    t("歌曲順序：{v0}", {v0: (plan.reordered ? t("會調整") : t("不變"))}),
    t("此交易會先備份曲庫，並核對播放清單以外的曲庫資料沒有改變。"),
    plan.note || "",
  ].join("\n");
  const accepted = await ask(t("確認播放清單變更"), details, t("備份並套用"), true);
  if (!accepted) { await cancel(); return; }
  await startMusicJob(path + "/apply", { token: plan.transactionToken });
}

function renderMusicSelection() {
  const tracks = state.music?.tracks || [];
  const available = new Set(tracks.map((track) => track.id));
  const ids = [...state.musicSelected].filter((id) => available.has(id));
  state.musicSelected = new Set(ids);
  const selectedIds = new Set(ids.map(String));
  const selectAll = $("#mu-select-all");
  selectAll.disabled = !tracks.length;
  selectAll.checked = !!tracks.length && ids.length === tracks.length;
  selectAll.indeterminate = ids.length > 0 && ids.length < tracks.length;
  selectAll.title = t(selectAll.checked ? "Clear selection" : "Select all");
  selectAll.setAttribute("aria-label", selectAll.title);
  for (const row of $$("#mu-table tbody tr")) {
    const selected = selectedIds.has(row.dataset.trackId);
    row.classList.toggle("selected", selected);
    row.setAttribute("aria-selected", String(selected));
    row.querySelector("input[type=checkbox]").checked = selected;
  }
  $("#mu-selection").textContent = ids.length ? t("已選取 {v0} 首歌曲", {v0: (ids.length)}) : t("尚未選取歌曲");
  const busy = state.musicUploadInProgress || !!state.musicJob && ["running", "awaiting_confirmation"].includes(state.musicJob.status);
  $("#mu-delete").disabled = !ids.length || busy;
  $("#mu-edit").disabled = ids.length !== 1 || busy;
  $("#mu-play").disabled = ids.length !== 1 || busy;
  $("#mu-replace").disabled = ids.length !== 1 || busy;
  $("#mu-add").disabled = busy;
}

$("#mu-select-all").onchange = (event) => {
  state.musicSelected = new Set(event.target.checked ? (state.music?.tracks || []).map((track) => track.id) : []);
  state.musicLastClicked = null;
  renderMusicSelection();
};

async function openMusic(force = false) {
  if (!state.udid || state.view !== "music") return;
  if (!force && state.musicFor === state.udid && state.music) { renderMusic(); return; }
  const udid = state.udid;
  $("#mu-status").textContent = t("正在讀取 iPhone 音樂曲庫…");
  try {
    state.music = await api(`/api/devices/${enc(udid)}/music`);
    state.musicFor = udid;
    state.musicSelected.clear();
    state.musicLastClicked = null;
    renderMusic();
  } catch (e) { $("#mu-status").textContent = t("讀取失敗：{v0}", {v0: (e.message)}); }
}

async function startMusicJob(path, json) {
  if (state.musicUploadInProgress) {
    toast(t("音樂檔仍在傳送至電腦，請等傳送完成。"), true);
    return;
  }
  if (state.musicJob && ["running", "awaiting_confirmation"].includes(state.musicJob.status)) {
    const message = t("音樂操作仍在進行中；請先等目前工作完成。");
    $("#mu-job").hidden = false;
    $("#mu-job").textContent = message;
    toast(message, true);
    return;
  }
  try {
    const musicJobSelection = path.endsWith("/music/delete")
      ? { trackIds: [...(json.track_ids || [])] }
      : path.endsWith("/music/playlists/delete")
        ? { playlistId: String(json.playlist_id || "") }
        : null;
    state.musicJob = await api(path, { json: { ...json, experimental: json.experimental ?? $("#mu-experimental").checked } });
    state.musicJobSelection = musicJobSelection;
    state.musicJobStarted = Date.now();
    state.musicPollFailures = 0;
    state.musicConfirmAsked = null;
    state.musicConfirmPending = null;
    renderMusicSelection();
    await pollMusicJob();
  } catch (e) {
    state.musicJobSelection = null;
    $("#mu-job").hidden = false;
    $("#mu-job").textContent = t("無法啟動音樂操作：{v0}", {v0: (e.message)});
    toast(e.message, true);
  }
}

function musicConfirmText(event, action) {
  const lines = [event.prompt || t("請確認這項音樂變更。")];
  if (Number(state.music?.user_version) === 2420000 && ["add", "delete"].includes(action)) {
    lines.unshift(t("iOS 27.3 Beta 音樂寫入尚未完成真機驗證；確認後才會開始寫入 iPhone。"));
  }
  if (event.tracks != null) lines.push(t("歌曲數：{v0}", {v0: (event.tracks)}));
  if (event.playlists != null) lines.push(t("播放清單數：{v0}", {v0: (event.playlists)}));
  if (Number(event.journal_reconciliation) > 0) {
    lines.push(t("本機管理日誌將依完整曲庫快照調和 {v0} 筆已不存在項目，並保留舊日誌副本；此步驟不會寫入 iPhone。", {v0: (event.journal_reconciliation)}));
  }
  if (event.name) lines.push(t("清單名稱：{v0}", {v0: (event.name)}));
  if (typeof event.selection === "string") {
    if (action === "delete") {
      const tracks = (state.musicJobSelection?.trackIds || []).map(musicTrack).filter(Boolean);
      const details = tracks.slice(0, 20).map((track) => `• ${track.title || t("（未命名）")} · ${track.artist || "—"}`);
      if (details.length) {
        if (tracks.length > details.length) details.push(t("…另有 {v0} 首", {v0: (tracks.length - details.length)}));
        lines.push(t("\n刪除歌曲：\n{v0}", {v0: (details.join("\n"))}));
      }
    } else if (action === "playlist_delete") {
      const playlist = state.music?.playlists?.find((item) => String(item.id) === state.musicJobSelection?.playlistId);
      if (playlist) {
        lines.push(t("\n播放清單：{v0}", {v0: (playlist.name || t("（未命名）"))}));
        lines.push(t("清單歌曲數：{v0}", {v0: (playlist.members?.length ?? 0)}));
      }
    }
  } else if (event.selection && typeof event.selection === "object") {
    const summary = JSON.stringify(event.selection, null, 2);
    if (summary && summary !== "{}" && summary !== "[]") lines.push(t("\n變更明細：\n{v0}", {v0: (summary.slice(0, 5000))}));
  }
  return lines.join("\n");
}

async function pollMusicJob() {
  const active = state.musicJob;
  if (!active) return;
  try {
    const job = await api(`/api/music/jobs/${active.id}`);
    state.musicPollFailures = 0;
    state.musicJob = job;
    const phaseLabels = { starting: t("準備音樂引擎"), connecting: t("正在連線並讀取曲庫"), executing: t("正在套用已確認的變更"), cancelling: t("正在取消"), export: t("正在匯出音訊"), index_audio: t("正在核對音訊"), metadata: t("正在更新標籤"), delete: t("正在刪除歌曲"), push: t("正在加入歌曲") };
    const progress = job.progress;
    const unitLabels = { tracks: t("首"), batches: t("批"), files: t("個檔案") };
    const countText = progress?.total != null ? `${progress.done ?? 0}/${progress.total}${progress.unit ? ` ${unitLabels[progress.unit] || progress.unit}` : ""}` : "";
    const percentText = Number.isFinite(progress?.percent) ? `${Math.round(progress.percent)}%` : "";
    const etaText = progress?.eta_ms > 0 ? t("預估剩餘 {v0} 秒", {v0: (Math.ceil(progress.eta_ms / 1000))}) : "";
    const progressText = [progress?.title, countText, percentText, etaText, progress?.message].filter(Boolean).join(" · ");
    const elapsed = state.musicJobStarted ? t("（已等待 {v0} 秒）", {v0: (Math.floor((Date.now() - state.musicJobStarted) / 1000))}) : "";
    const quietSeconds = job.last_event_at ? Math.max(0, Math.floor(Date.now() / 1000 - job.last_event_at)) : 0;
    const quietHint = job.status === "running" && quietSeconds >= 20 ? t(" · 引擎 {v0} 秒沒有回報新進度，工作仍在執行；請勿重複按刪除", {v0: (quietSeconds)}) : "";
    const cacheHint = job.cache_counts ? t(" · 指紋快取重用 {v0} 首、新存 {v1} 首", {v0: (job.cache_counts.reused), v1: (job.cache_counts.stored)}) : "";
    const skipped = Array.isArray(job.result?.skipped) ? job.result.skipped : [];
    const skippedText = skipped.map((item) => `${item.path || t("音樂檔")}：${item.reason || t("未加入")}`).join("\n");
    const fileText = (job.file_progress || []).map((item) => {
      const transfer = item.bytes_total ? `（${fmtBytes(item.bytes_done || 0)} / ${fmtBytes(item.bytes_total)}）` : "";
      const status = item.status === "verified" ? t("已驗證") : item.status === "uploading" ? t("傳送中") : item.status === "skipped" ? t("略過") : t("準備中");
      return `${status}：${item.name}${transfer}${item.reason ? `（${item.reason}）` : ""}`;
    }).join("\n");
    const line = job.status === "awaiting_confirmation" ? t("等待你確認裝置變更…")
      : job.status === "running" ? `${phaseLabels[job.phase] || job.phase || t("執行中")}${progressText ? ` · ${progressText}` : job.message ? ` · ${job.message}` : ""}${elapsed}${quietHint}`
      : job.status === "done" && skipped.length ? t("操作結束，但有 {v0} 個音樂檔未加入。", {v0: (skipped.length)})
      : job.status === "done" ? t("操作完成。{v0}", {v0: (cacheHint)})
      : job.status === "blocked" ? t("安全檢查未通過。")
      : job.status === "cancelled" ? t("已取消，未執行後續寫入。")
      : `${job.error || t("操作失敗。")}${cacheHint}`;
    $("#mu-job").hidden = false;
    const backupPath = job.result?.localBackupDirectory || job.result?.local_backup_directory || job.result?.output_directory;
    const retainedUploadText = job.retained_upload ? t("\n新增未完成，來源音樂已保留在電腦，供恢復前次批次使用：{v0}", {v0: (job.retained_upload)}) : "";
    $("#mu-job").textContent = `${line}${fileText ? `\n${fileText}` : ""}${skippedText ? `\n${skippedText}` : ""}${job.error ? `\n${job.error}` : ""}${retainedUploadText}${backupPath && job.status === "done" ? t("\n輸出／保留備份：{v0}", {v0: (backupPath)}) : ""}`;
    if (job.confirmation) {
      const key = `${job.id}:${job.confirmation.seq}`;
      if (state.musicConfirmAsked !== key) {
        state.musicConfirmAsked = key;
        const accepted = await ask(t("確認音樂變更"), musicConfirmText(job.confirmation, job.action), t("確認並執行"), job.action === "delete" || job.action === "playlist_delete");
        state.musicConfirmPending = { key, accepted };
      }
      if (state.musicConfirmPending?.key === key) {
        await api(`/api/music/jobs/${job.id}/confirm`, { json: { confirm: state.musicConfirmPending.accepted } });
        state.musicConfirmPending = null;
      }
    }
    renderMusicSelection();
    if (["done", "error", "blocked", "cancelled"].includes(job.status)) {
      if (job.status === "done" && job.action === "preview") {
        const player = $("#mu-player");
        player.src = `/api/music/jobs/${enc(job.id)}/audio`;
        player.hidden = false;
        player.load();
      } else if (job.status === "done") await openMusic(true);
      return;
    }
    setTimeout(pollMusicJob, 500);
  } catch (e) {
    state.musicPollFailures += 1;
    $("#mu-job").hidden = false;
    $("#mu-job").textContent = t("暫時讀不到音樂工作狀態：{v0}。工作不會因此重新執行；{v1} 秒後重試。", {v0: (e.message), v1: (Math.min(8, state.musicPollFailures))});
    setTimeout(pollMusicJob, Math.min(8000, 1000 * 2 ** Math.min(state.musicPollFailures - 1, 3)));
  }
}

$("#mu-refresh").onclick = () => openMusic(true);
$("#mu-export").onclick = async () => {
  try {
    const picked = await api("/api/pick/folder", { method: "POST" });
    if (picked.path) await startMusicJob(`/api/devices/${enc(state.udid)}/music/export`, { destination: picked.path });
  } catch (error) { toast(error.message, true); }
};
$("#mu-tabs").onclick = (e) => { const button = e.target.closest("[data-music-tab]"); if (button) { state.musicTab = button.dataset.musicTab; renderMusic(); } };
$("#mu-pl-search").oninput = renderPlaylistEditor;
$("#mu-pl-save").onclick = saveMusicPlaylistEdit;
$("#mu-add").onclick = () => $("#mu-files").click();
$("#mu-files").onchange = async (e) => {
  const files = [...e.target.files]; e.target.value = ""; if (!files.length) return;
  if (state.musicJob && ["running", "awaiting_confirmation"].includes(state.musicJob.status)) { toast(t("音樂操作進行中，請等它完成。"), true); return; }
  state.musicUploadInProgress = true;
  renderMusicSelection();
  try {
    const form = new FormData(); for (const file of files) form.append("files", file, file.name);
    const experimental = $("#mu-experimental").checked || Number(state.music?.user_version) === 2420000;
    form.append("experimental", experimental ? "true" : "false");
    form.append("flac_to_alac", $("#mu-flac-to-alac").checked ? "true" : "false");
    state.musicJob = await uploadMusicFiles(form, files.length);
    state.musicJobStarted = Date.now();
    state.musicPollFailures = 0;
    state.musicConfirmAsked = null;
    state.musicConfirmPending = null;
    await pollMusicJob();
  } catch (error) {
    $("#mu-job").hidden = false;
    $("#mu-job").textContent = t("加入音樂失敗：{v0}", {v0: (error.message)});
    toast(error.message, true);
  } finally {
    state.musicUploadInProgress = false;
    renderMusicSelection();
  }
};
$("#mu-delete").onclick = async () => {
  const experimental = $("#mu-experimental").checked || Number(state.music?.user_version) === 2420000;
  return startMusicJob(`/api/devices/${enc(state.udid)}/music/delete`, { track_ids: [...state.musicSelected], experimental });
};
$("#mu-new-playlist").onclick = async () => {
  const name = prompt(t("播放清單名稱")); if (name == null || !name.trim()) return;
  await startMusicJob(`/api/devices/${enc(state.udid)}/music/playlists`, { name: name.trim(), tracks: [...state.musicSelected] });
};
$("#mu-edit").onclick = () => {
  const track = musicTrack([...state.musicSelected][0]); if (!track) return;
  $("#mu-edit-track").textContent = `${track.title || t("（未命名）")} · ${track.artist || "—"}`;
  $("#mu-tag-error").hidden = true;
  $("#mu-tag-error").textContent = "";
  for (const [id, key] of [["mu-title", "title"], ["mu-artist", "artist"], ["mu-album", "album"], ["mu-album-artist", "album_artist"], ["mu-genre", "genre"], ["mu-composer", "composer"], ["mu-year", "year"], ["mu-track-number", "track_number"]]) $("#" + id).value = track[key] ?? "";
  $("#dlg-metadata").showModal();
};
$("#mu-play").onclick = () => startMusicJob(`/api/devices/${enc(state.udid)}/music/preview`, { track_id: [...state.musicSelected][0] });
$("#mu-replace").onclick = () => $("#mu-replace-file").click();
$("#mu-replace-file").onchange = async (e) => {
  const file = e.target.files[0]; e.target.value = ""; if (!file) return;
  const track = musicTrack([...state.musicSelected][0]); if (!track) return;
  try {
    const form = new FormData(); form.append("track", track.id); form.append("file", file, file.name);
    const response = await fetch(`/api/devices/${enc(state.udid)}/music/replace/preview`, { method: "POST", body: form });
    if (!response.ok) { let message = response.statusText; try { message = (await response.json()).detail || message; } catch {} throw new Error(message); }
    const plan = await response.json();
    if (!plan.canApply) {
      await ask(t("無法安全套用替換"), t("已完成預覽，但曲庫版本或資料表結構不符合目前實驗交易資格。\n\n{v0}", {v0: (plan.note || t("iPhone 未變更。"))}), t("知道了"));
      await api(`/api/devices/${enc(state.udid)}/music/replace/cancel`, { json: { token: plan.transactionToken } });
      return;
    }
    const lines = [
      `${plan.title || track.title} · ${plan.artist || track.artist}`,
      t("音訊：{v0} → {v1}；取樣率 {v2} → {v3} Hz；聲道 {v4} → {v5}", {v0: (plan.oldCodec), v1: (plan.newCodec), v2: (plan.oldSampleRate), v3: (plan.newSampleRate), v4: (plan.oldChannels), v5: (plan.newChannels)}),
      t("播放次數 {v0}、跳過次數 {v1}、評分 {v2}", {v0: (plan.playCountUser), v1: (plan.skipCountUser), v2: (plan.userRating)}),
      t("影響播放清單：{v0}", {v0: (plan.affectedPlaylists?.length ? plan.affectedPlaylists.join("、") : t("無"))}),
      t("此交易保留歌曲 ID、播放統計、評分與播放清單關聯；原音檔與曲庫備份會保留在電腦。"),
      plan.note || "",
    ].filter(Boolean).join("\n");
    if (!$("#mu-experimental").checked) {
      await ask(t("需要啟用實驗模式"), t("這項音檔替換只適用於已完整建模但尚未真機驗證的 iOS 27.3 Beta。\n請先勾選頁面上的實驗模式，再重新預覽。\n\n") + lines, t("知道了"));
      await api(`/api/devices/${enc(state.udid)}/music/replace/cancel`, { json: { token: plan.transactionToken } });
      return;
    }
    const accepted = await ask(t("確認替換音檔"), lines, t("建立備份並替換"), true);
    if (!accepted) { await api(`/api/devices/${enc(state.udid)}/music/replace/cancel`, { json: { token: plan.transactionToken } }); return; }
    state.musicJob = await api(`/api/devices/${enc(state.udid)}/music/replace/apply`, { json: { token: plan.transactionToken, experimental: true } });
    state.musicJobStarted = Date.now();
    state.musicConfirmAsked = null; await pollMusicJob();
  } catch (error) { toast(error.message, true); }
};
$("#mu-save-tags").onclick = async () => {
  const trackId = [...state.musicSelected][0];
  const track = musicTrack(trackId);
  if (!track) return;
  const fields = {};
  const cleared = [];
  for (const [key, id, label] of [["title", "mu-title", t("歌曲名稱")], ["artist", "mu-artist", t("演出者")], ["album", "mu-album", t("專輯")], ["album_artist", "mu-album-artist", t("專輯演出者")], ["genre", "mu-genre", t("曲風")], ["composer", "mu-composer", t("作曲者")], ["year", "mu-year", t("年份")], ["track_number", "mu-track-number", t("曲目編號")]]) {
    const value = $("#" + id).value;
    if (value === String(track[key] ?? "")) continue;
    if (value === "") { cleared.push(label); continue; }
    fields[key] = value;
  }
  if (cleared.length) {
    $("#mu-tag-error").textContent = t("目前不支援清空標籤欄位：{v0}。請填入新值或還原原值。", {v0: (cleared.join("、"))});
    $("#mu-tag-error").hidden = false;
    return;
  }
  if (!Object.keys(fields).length) {
    $("#mu-tag-error").textContent = t("沒有欄位變更。");
    $("#mu-tag-error").hidden = false;
    return;
  }
  $("#dlg-metadata").close();
  await startMusicJob(`/api/devices/${enc(state.udid)}/music/metadata`, { track_id: trackId, fields });
};

state.ovShowAll = false;
function renderOverview() {
  const d = current();
  if (!d) return;
  const yesNo = (v) => v == null ? null : v ? t("Yes") : t("No");
  const rows = [
    [t("Status"), d.connection === "USB" ? t("Connected via USB") : t("Connected via Wi-Fi")],
    [t("Name"), d.name],
    [t("Model"), d.model_name || d.product_type],
    ["iOS", d.ios ? `iOS ${d.ios} (${d.build})` : null],
    [t("Phone number"), d.phone],
    [t("Carrier"), d.carrier],
    [t("Serial number"), d.serial],
    ["UDID", d.udid],
    [t("Passcode enabled"), yesNo(d.passcode)],
    [t("Product type"), d.product_type],
    [t("Model number"), [d.model, d.region].filter(Boolean).join(" ") || null],
    [t("Board"), d.hardware_model],
    ["ECID", d.ecid != null ? `${d.ecid} (0x${BigInt(d.ecid).toString(16).toUpperCase()})` : null],
    ["IMEI", d.imei],
    ["IMEI 2", d.imei2],
    [t("Wi-Fi address"), d.wifi_mac],
    ["Bluetooth", d.bt_mac],
    [t("Modem (baseband)"), d.baseband],
    ["iBoot", d.iboot],
    [t("Activation"), d.activation === "Activated" ? t("Activated") : d.activation],
    [t("Time zone"), d.timezone],
  ].filter(([, v]) => v != null && v !== "");
  const dl = $("#ov-info");
  dl.innerHTML = "";
  for (const [k, v] of state.ovShowAll ? rows : rows.slice(0, 9)) {
    const dt = document.createElement("dt"), dd = document.createElement("dd");
    dt.textContent = k; dd.textContent = v;
    dl.append(dt, dd);
  }
  $("#ov-showall").textContent = state.ovShowAll ? t("Show less") : t("Show all");

  renderBattery(d);
  refreshLiveBattery(d.udid);

  renderStorage(d);
  const sw = $("#ov-wifi");
  sw.checked = !!d.wifi_enabled;
  sw.disabled = d.wifi_enabled == null;
}

function renderBattery(device) {
  const cached = state.liveBattery.get(device.udid);
  const battery = cached ? cached.value : { level: device.battery, charging: device.charging };
  const level = battery?.level;
  $("#ov-battery").textContent = level != null ? `${level}%` : "—";
  $("#ov-battery-fill").style.width = `${level ?? 0}%`;
  $("#ov-battery-fill").classList.toggle("low", level != null && level <= 20);
  $("#ov-charging").textContent = level == null ? t("Battery status unavailable") :
    battery.full ? t("Fully charged") : battery.charging ? t("⚡ Charging") :
      battery.charging === false ? t("Not charging") : "";
}

async function refreshLiveBattery(udid) {
  if (!udid || document.hidden || state.batteryPending.has(udid)) return;
  const cached = state.liveBattery.get(udid);
  if (cached && Date.now() - cached.time < 15000) return;
  state.batteryPending.add(udid);
  try {
    const value = await api(`/api/devices/${enc(udid)}/battery`);
    state.liveBattery.set(udid, { value, time: Date.now() });
  } catch {
    state.liveBattery.set(udid, { value: null, time: Date.now() });
  } finally {
    state.batteryPending.delete(udid);
    if (state.udid === udid && state.view === "overview" && current()) renderBattery(current());
  }
}

// Storage details use app sizes and the on-device DCIM scan. Both are measured in the background.
async function loadStorageDetails(udid) {
  if (!udid || state.storageLoading.has(udid)) return;
  state.storageLoading.add(udid);
  try {
    await api(`/api/devices/${enc(udid)}/storage/scan`, { method: "POST" });
    while (state.udid === udid && state.view === "overview") {
      const details = await api(`/api/devices/${enc(udid)}/storage`);
      state.storageDetails.set(udid, details);
      if (current()) renderStorage(current());
      if (details.apps.status !== "computing" && details.photo_status !== "scanning") break;
      await new Promise((resolve) => setTimeout(resolve, 2500));
    }
  } catch {
    state.storageDetails.set(udid, { apps: { status: "error" }, photo_status: "error" });
    if (state.udid === udid && state.view === "overview" && current()) renderStorage(current());
  } finally {
    state.storageLoading.delete(udid);
  }
}

function renderStorage(d) {
  const bar = $("#ov-storage-bar"), legend = $("#ov-storage-legend");
  bar.innerHTML = legend.innerHTML = "";
  if (!d.disk_total || d.disk_free == null) { $("#ov-disk").textContent = t("unlock the iPhone to see"); return; }
  const free = Math.max(0, Math.min(d.disk_total, d.disk_free));
  const used = d.disk_total - free;
  $("#ov-disk").textContent = t("{used} used of {total}", { used: fmtBytes(used), total: fmtBytes(d.disk_total) });
  const details = state.storageDetails.get(d.udid);
  const parts = [
    [t("System"), d.system_size, "#8e8e93"],
    [t("App size"), details?.apps.app, "#0a84ff"],
    [t("App data"), details?.apps.data, "#5856d6"],
    [t("Photos"), details?.images, "#34c759"],
    [t("Videos"), details?.videos, "#5ac8fa"],
  ];
  const known = parts.reduce((sum, [, bytes]) => sum + (bytes ?? 0), 0);
  if (known <= used) parts.push([t("Other"), used - known, "#ff9f0a"]);
  parts.push([t("Free"), free, "var(--line)"]);
  if (known > used) {
    const segment = document.createElement("span");
    segment.style.width = `${(used / d.disk_total) * 100}%`;
    segment.style.background = "#8e8e93";
    bar.appendChild(segment);
  }
  for (const [label, bytes, color] of parts) {
    if (bytes > 0 && known <= used) {
      const seg = document.createElement("span");
      seg.style.width = `${(bytes / d.disk_total) * 100}%`;
      seg.style.background = color;
      seg.title = `${label} · ${fmtBytes(bytes)}`;
      bar.appendChild(seg);
    }
    const li = document.createElement("span");
    li.innerHTML = `<i></i><b></b><span class="muted"></span>`;
    li.querySelector("i").style.background = color;
    li.querySelector("b").textContent = label;
    li.querySelector(".muted").textContent = bytes == null ? t("Not measured") :
      `${fmtBytes(bytes)} · ${((bytes / d.disk_total) * 100).toLocaleString(LOCALE, { maximumFractionDigits: 1 })}%`;
    legend.appendChild(li);
  }
  if (!details || details.apps.status !== "ready" || details.photo_status !== "done" || known > used) {
    const hint = document.createElement("span");
    hint.className = "muted small";
    hint.textContent = known > used ? t("Storage measurements overlap.") :
      details?.apps.status === "error" || details?.photo_status === "error" ? t("Storage measurement failed.") :
      t("Measuring storage in the background…");
    legend.appendChild(hint);
  }
}

$("#ov-showall").onclick = () => { state.ovShowAll = !state.ovShowAll; renderOverview(); };
$$("[data-go]").forEach((b) => (b.onclick = () => showView(b.dataset.go)));

function renderHero() {
  const d = current();
  $("#hero").hidden = !d;
  if (!d) return;
  $("#hero-name").textContent = d.mode ? (d.product_type || "iPhone") : (d.name || "iPhone");
  $("#hero-sub").textContent = d.mode ? (MODE_LABEL[d.mode] || t("Unknown"))
    : [d.model_name || d.product_type, d.ios ? `iOS ${d.ios}` : null].filter(Boolean).join(" · ");
  $("#hero-time").textContent = new Date().toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit" });
  $("#hero-screen").classList.toggle("off", !!d.mode);
}

$("#ov-wifi").onchange = async (e) => {
  try {
    await api(`/api/devices/${state.udid}/wifi`, { json: { enabled: e.target.checked } });
    current().wifi_enabled = e.target.checked;
    state.wifiReconnectUDID = e.target.checked ? state.udid : null;
    if (e.target.checked) refreshDevices(true);
  } catch (err) {
    e.target.checked = !e.target.checked;
    toast(t("Couldn't change it: {error}", { error: err.message }));
  }
};

/* ---------------- Recovery / DFU ---------------- */

const MODE_NOTICE = {
  recovery: t("The device is in Recovery mode (iBoot). You can restart it into iOS or switch to DFU mode."),
  dfu: t("The device is in DFU mode (black screen). DFU can't be exited by software: do a force restart — the app shows how."),
  restore: t("The device is in the restore environment. Wait for the process to finish without unplugging the cable."),
  unknown: t("Unknown state."),
};

function renderMode() {
  const d = current();
  $("#md-name").textContent = d.product_type || "iPhone";
  $("#md-state").textContent = MODE_LABEL[d.mode] || t("Unknown");
  $("#md-notice").textContent = MODE_NOTICE[d.mode] || "";
  $("#md-model").textContent = d.product_type || t("unknown");
  $("#md-serial").textContent = d.serial || "—";
  $("#md-ecid").textContent = `${d.ecid} (0x${BigInt(d.ecid).toString(16).toUpperCase()})`;
  $("#md-board").textContent = `CPID 0x${d.cpid.toString(16).toUpperCase()} · BDID 0x${d.bdid.toString(16).toUpperCase().padStart(2, "0")}`;
  $("#md-exit-recovery").hidden = d.mode !== "recovery";
  $("#md-enter-dfu").hidden = d.mode !== "recovery";
  $("#md-exit-dfu").hidden = d.mode !== "dfu";
}

$("#ov-recovery").onclick = () => {
  if (current()?.connection !== "USB") { toast(t("Connect the iPhone with the USB cable.")); return; }
  $("#dlg-recovery").showModal();
};
$("#dlg-recovery").onclose = async () => {
  if ($("#dlg-recovery").returnValue !== "ok") return;
  const btn = $("#ov-recovery");
  btn.disabled = true;
  try {
    await api(`/api/devices/${state.udid}/recovery/enter`, { method: "POST" });
    toast(t("Restarting into Recovery mode…"), false);
  } catch (e) { toast(e.message); }
  finally { btn.disabled = false; }
};
$("#md-exit-recovery").onclick = async (e) => {
  e.target.disabled = true;
  try {
    await api(`/api/modes/${current().ecid}/recovery/exit`, { method: "POST" });
    toast(t("Restarting into iOS… this can take up to a minute."), false);
  } catch (err) { toast(err.message); }
  finally { e.target.disabled = false; }
};
$("#ov-dfu").onclick = () => {
  if (current()?.connection !== "USB") { toast(t("Connect the iPhone with the USB cable.")); return; }
  openDfuGuide("enter");
};
$("#md-enter-dfu").onclick = () => openDfuGuide("enter");
$("#md-exit-dfu").onclick = () => openDfuGuide("exit");

// Which button combination this model uses
function dfuMethod(pt) {
  const m = /^(iPhone|iPad|iPod)(\d+),/.exec(pt || "");
  if (!m) return "modern";
  const fam = m[1], major = +m[2];
  if (fam === "iPod") return "home";
  if (fam === "iPhone") return major >= 10 ? "modern" : major === 9 ? "volume" : "home";
  return major <= 7 || major === 11 || major === 12 ? "home" : "modern";  // iPads with a Home button
}

function dfuSteps(kind, pt) {
  const ipad = (pt || "").startsWith("iPad");
  const side = ipad ? t("the top button") : t("the side button");
  const up = ipad ? t("the volume button nearest the top button") : t("the volume up button");
  const down = ipad ? t("the volume button farthest from the top button") : t("the volume down button");
  const v = { side, up, down };
  const method = dfuMethod(pt);
  if (kind === "exit") {  // force restart
    if (method === "home") return [{ t: t("Hold the Home button and {side} together until the Apple logo appears", v), s: 15 }];
    if (method === "volume") return [{ t: t("Hold {side} and {down} together until the Apple logo appears", v), s: 15 }];
    return [
      { t: t("Quickly press and release {up}", v), s: 1 },
      { t: t("Quickly press and release {down}", v), s: 1 },
      { t: t("Hold {side} until the Apple logo appears", v), s: 15 },
    ];
  }
  if (method === "home") return [
    { t: t("Hold the Home button and {side} together", v), s: 8 },
    { t: t("Release {side} and keep holding the Home button", v), s: 10 },
  ];
  if (method === "volume") return [
    { t: t("Hold {side} and {down} together", v), s: 8 },
    { t: t("Release {side} and keep holding {down}", v), s: 10 },
  ];
  return [
    { t: t("Quickly press and release {up}", v), s: 1 },
    { t: t("Quickly press and release {down}", v), s: 1 },
    { t: t("Hold {side} until the screen goes dark", v), s: 10 },
    { t: t("Without letting go, also hold {down}", v), s: 5 },
    { t: t("Release {side} and keep holding {down}", v), s: 10 },
  ];
}

const dfu = { kind: null, ecid: null, steps: [], step: -1, left: 0, timer: null, poll: null, done: false };

function openDfuGuide(kind) {
  const d = current();
  Object.assign(dfu, { kind, ecid: String(d.ecid), steps: dfuSteps(kind, d.product_type), step: -1, done: false });
  $("#dfu-title").textContent = kind === "enter" ? t("Enter DFU mode") : t("Exit DFU mode");
  $("#dfu-intro").textContent = kind === "enter"
    ? t("Keep the cable connected. Read the steps, rest your fingers on the buttons and click Start: the app times each step. In DFU the screen stays completely black — if the Apple logo or the Recovery screen appears, you held too long; try again.")
    : t("DFU can't be exited by software. Do a force restart:");
  setDfuStatus("");
  $("#dfu-start").hidden = false;
  $("#dfu-start").textContent = t("Start");
  renderDfuSteps();
  $("#dlg-dfu").showModal();
  clearInterval(dfu.poll);
  dfu.poll = setInterval(checkDfu, 1000);
}

function renderDfuSteps() {
  const ol = $("#dfu-steps");
  ol.innerHTML = "";
  dfu.steps.forEach((s, i) => {
    const li = document.createElement("li");
    li.className = i < dfu.step || dfu.done ? "done" : i === dfu.step ? "now" : "";
    li.textContent = s.t;
    if (i === dfu.step && !dfu.done && s.s > 1) li.insertAdjacentHTML("beforeend", `<span class="count">${dfu.left}s</span>`);
    ol.appendChild(li);
  });
}

function setDfuStatus(text, cls = "") {
  const el = $("#dfu-status");
  el.textContent = text;
  el.className = "dfu-status " + cls;
}

$("#dfu-start").onclick = () => {
  clearInterval(dfu.timer);
  Object.assign(dfu, { step: 0, left: dfu.steps[0].s, done: false });
  $("#dfu-start").hidden = true;
  setDfuStatus("");
  renderDfuSteps();
  dfu.timer = setInterval(() => {
    if (--dfu.left > 0) { renderDfuSteps(); return; }
    if (++dfu.step < dfu.steps.length) { dfu.left = dfu.steps[dfu.step].s; renderDfuSteps(); return; }
    clearInterval(dfu.timer);
    dfu.step = dfu.steps.length;
    renderDfuSteps();
    setDfuStatus(t("Waiting for the device…"));
    dfu.timer = setTimeout(() => {  // give it a few seconds to show up before calling it a failure
      if (dfu.done) return;
      setDfuStatus(dfu.kind === "enter" ? t("DFU not detected. The timing of each step matters — try again.") : t("The device is still in DFU. Try again."), "bad");
      $("#dfu-start").hidden = false;
      $("#dfu-start").textContent = t("Try again");
    }, 8000);
  }, 1000);
};

async function checkDfu() {
  if (dfu.done) return;
  let m;
  try { m = await api("/api/modes"); } catch { return; }
  const d = m.devices.find((x) => x.ecid === dfu.ecid);
  let ok = null;
  if (dfu.kind === "enter" && d?.state === "dfu") ok = t("DFU detected! You can release the buttons.");
  if (dfu.kind === "exit" && dfu.step >= 0 && d?.state !== "dfu") ok = d ? t("Out of DFU — the device is starting up.") : t("Out of DFU — the device is restarting.");
  if (!ok) return;
  dfu.done = true;
  clearInterval(dfu.timer); clearTimeout(dfu.timer);
  renderDfuSteps();
  setDfuStatus(ok, "ok");
  $("#dfu-start").hidden = true;
  refreshDevices();
}

$("#dlg-dfu").onclose = () => { clearInterval(dfu.poll); clearInterval(dfu.timer); clearTimeout(dfu.timer); };

/* ---------------- photos ---------------- */

// Two sources, merged: the files on the iPhone (/DCIM scan: real size, downloadable) and the Photos
// database (the whole library incl. items only in iCloud, media types, albums).
async function openPhotos(force = false) {
  const udid = state.udid;
  if (state.photosLoadedFor === udid && !force) { renderPhotoSide(); return; }
  state.photosLoadedFor = udid;
  if (state.libFor !== udid || force) { state.lib = null; state.libFor = null; }
  $("#ph-grid").innerHTML = "";
  $("#ph-status").textContent = t("Reading the iPhone library…");
  const libPromise = state.lib ? Promise.resolve() : loadLibrary(udid, force);
  try {
    await api(`/api/devices/${udid}/photos/scan${force ? "?force=true" : ""}`, { method: "POST" });
    while (true) {
      const res = await api(`/api/devices/${udid}/photos`);
      if (state.udid !== udid) return;
      if (res.status === "done") { state.scanItems = res.items; break; }
      if (res.status === "error") throw new Error(res.error);
      $("#ph-status").textContent = t("Reading the iPhone library… {n} items", { n: res.done });
      await new Promise((r) => setTimeout(r, 700));
    }
  } catch (e) {
    state.photosLoadedFor = null;
    $("#ph-status").textContent = t("Error reading photos: {error}", { error: e.message });
    return;
  }
  state.selected.clear();
  mergeLibrary();
  renderPhotoSide();
  applyFilter();
  await libPromise;
}

async function loadLibrary(udid, refresh) {
  $("#ph-side").innerHTML = `<div class="muted small"><span class="spinner"></span> ${t("Reading albums and media types from the Photos app…")}</div>`;
  try {
    const lib = await api(`/api/devices/${udid}/library${refresh ? "?refresh=true" : ""}`);
    if (state.udid !== udid) return;
    state.lib = lib;
    state.libFor = udid;
    state.albumSets = new Map(lib.albums.map((a) => [a.id, new Set(a.items)]));
  } catch (e) {
    if (state.udid === udid) $("#ph-side").innerHTML = `<div class="muted small"></div>`, $("#ph-side .small").textContent = t("Albums unavailable: {error}", { error: e.message });
    return;
  }
  if (state.scanItems) { mergeLibrary(); applyFilter(); }
  renderPhotoSide();
}

function mergeLibrary() {
  const scan = state.scanItems || [];
  if (!state.lib) {
    state.items = scan.map((i) => ({ ...i, flags: i.kind === "video" ? F.VIDEO : 0, cloud: false }));
    return;
  }
  const byPath = new Map(scan.map((i) => [i.path, i]));
  const seen = new Set();
  state.items = state.lib.items.map(([pk, path, date, flags, size, guid]) => {
    const s = byPath.get(path);
    if (s) { seen.add(path); return { ...s, pk, guid, flags, cloud: false, btime: date || s.btime }; }
    // size: the original's size as the Photos database records it (the file itself is in iCloud)
    return { path, pk, guid, flags, cloud: true, name: path.slice(path.lastIndexOf("/") + 1),
      kind: flags & F.VIDEO ? "video" : "image", size: size || 0, btime: date, mtime: date };
  });
  for (const s of scan) if (!seen.has(s.path)) state.items.push({ ...s, flags: s.kind === "video" ? F.VIDEO : 0, cloud: false });
}

/* sort + group (shared by photos and the file browser) */
const DAY_FMT = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "long", year: "numeric", weekday: "short" });
function dateGroupKey(ms, group) {
  const d = new Date(ms), y = d.getFullYear(), m = String(d.getMonth() + 1).padStart(2, "0");
  if (group === "year") return `${y}`;
  if (group === "month") return `${y}-${m}`;
  return `${y}-${m}-${String(d.getDate()).padStart(2, "0")}`;
}
function dateGroupLabel(key, group) {
  if (group === "year") return key;
  if (group === "month") return monthLabel(key);
  const [y, m, d] = key.split("-").map(Number);
  return DAY_FMT.format(new Date(y, m - 1, d));
}
// Sorts in place. With groups, groups follow the date direction and the chosen order applies inside each one.
function sortItems(list, sort, groupOf, timeOf, sizeOf) {
  const [field, dir] = sort.split("-");
  const sign = dir === "asc" ? 1 : -1;
  const groupSign = field === "date" ? sign : -1;
  const key = field === "size" ? sizeOf : timeOf;
  return list.sort((a, b) => {
    if (groupOf) {
      const ga = groupOf(a), gb = groupOf(b);
      if (ga !== gb) return (ga < gb ? -1 : 1) * groupSign;
    }
    return (key(a) - key(b)) * sign;
  });
}
function loadPref(name, fallback) { try { return localStorage.getItem(name) || fallback; } catch { return fallback; } }
function savePref(name, value) { try { localStorage.setItem(name, value); } catch {} }

async function syncSystemTextScale() {
  try {
    const response = await fetch("/api/system/text-scale", { cache: "no-store" });
    if (!response.ok) return;
    const { scale } = await response.json();
    if (Number.isFinite(scale)) document.documentElement.style.setProperty("--ui-text-scale", Math.min(2.25, Math.max(1, scale)));
  } catch {}
}
syncSystemTextScale();
setInterval(syncSystemTextScale, 5000);

state.phSort = loadPref("ph-sort", "date-desc");
state.phGroup = loadPref("ph-group", "month");
$("#ph-sort").value = state.phSort;
$("#ph-group").value = state.phGroup;
$("#ph-sort").onchange = (e) => { state.phSort = e.target.value; savePref("ph-sort", state.phSort); applyFilter(); };
$("#ph-group").onchange = (e) => { state.phGroup = e.target.value; savePref("ph-group", state.phGroup); applyFilter(); };
const photoGroup = (it) => state.phGroup === "none" ? "" : dateGroupKey(itemTime(it), state.phGroup);

/* library side panel: Library / Media types / Albums, like the Photos app (and iMazing) */
// item flags, as app/albums.py sends them
const F = { FAV: 1, HIDDEN: 2, TRASHED: 4, LIVE: 8, SCREENSHOT: 16, PANO: 32, SLOMO: 64, TIMELAPSE: 128, SCREENREC: 256,
  PORTRAIT: 512, CINEMATIC: 1024, BURST: 2048, ANIMATED: 4096, SELFIE: 8192, VIDEO: 16384 };
const visible = (i) => !(i.flags & (F.HIDDEN | F.TRASHED));
const hasFlag = (f) => (i) => visible(i) && (i.flags & f);
const SIDE_ICONS = {
  all: '<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m21 16-5-5-8 8"/>',
  local: '<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M10.5 18.5h3"/>',
  fav: '<path d="M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.6A4 4 0 0 1 19 10c0 5.6-7 10-7 10z"/>',
  hidden: '<path d="M3 3l18 18M10.6 6.2A9.8 9.8 0 0 1 12 6c5 0 9 6 9 6a16 16 0 0 1-3 3.5M6.6 6.6C4.4 8 3 12 3 12s4 6 9 6a8.6 8.6 0 0 0 4-1"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  type: '<rect x="4" y="5" width="16" height="14" rx="3"/>',
  video: '<rect x="3" y="6" width="13" height="12" rx="2"/><path d="m16 10 5-3v10l-5-3"/>',
  live: '<circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r="6.5" stroke-dasharray="2 2"/>',
  album: '<path d="M4 8h16v11H4zM6 5h12"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
};
const PHOTO_GROUPS = [
  [t("Library"), [
    ["all", t("All Photos"), "all", visible],
    ["local", t("On the iPhone (downloadable)"), "local", (i) => visible(i) && !i.cloud],
    ["fav", t("Favorites"), "fav", hasFlag(F.FAV)],
    ["hidden", t("Hidden"), "hidden", (i) => (i.flags & F.HIDDEN) && !(i.flags & F.TRASHED)],
    ["trash", t("Recently Deleted"), "trash", (i) => i.flags & F.TRASHED],
  ]],
  [t("Media Types"), [
    ["std", t("Standard photos"), "type", (i) => visible(i) && !(i.flags & (F.VIDEO | F.LIVE | F.SCREENSHOT | F.PANO | F.PORTRAIT | F.BURST | F.ANIMATED))],
    ["video", t("Videos"), "video", hasFlag(F.VIDEO)],
    ["selfie", t("Selfies"), "type", hasFlag(F.SELFIE)],
    ["live", t("Live Photos"), "live", hasFlag(F.LIVE)],
    ["portrait", t("Portrait"), "type", hasFlag(F.PORTRAIT)],
    ["pano", t("Panoramas"), "type", hasFlag(F.PANO)],
    ["timelapse", t("Time-lapse"), "video", hasFlag(F.TIMELAPSE)],
    ["slomo", t("Slo-mo"), "video", hasFlag(F.SLOMO)],
    ["cinematic", t("Cinematic"), "video", hasFlag(F.CINEMATIC)],
    ["burst", t("Bursts"), "type", hasFlag(F.BURST)],
    ["screenshot", t("Screenshots"), "type", hasFlag(F.SCREENSHOT)],
    ["screenrec", t("Screen Recordings"), "video", hasFlag(F.SCREENREC)],
    ["animated", t("Animated"), "type", hasFlag(F.ANIMATED)],
  ]],
];
state.phView = "all";

function groupFilter(id) {
  if (id.startsWith("album-")) {
    const set = state.albumSets?.get(Number(id.slice(6)));
    return (i) => set && set.has(i.pk) && visible(i);
  }
  for (const [, entries] of PHOTO_GROUPS) for (const [gid, , , fn] of entries) if (gid === id) return fn;
  return visible;
}
function groupTitle(id) {
  if (id.startsWith("album-")) return state.lib?.albums.find((a) => `album-${a.id}` === id)?.title || t("Album");
  for (const [, entries] of PHOTO_GROUPS) for (const [gid, title] of entries) if (gid === id) return title;
  return t("All Photos");
}

function renderPhotoSide() {
  const side = $("#ph-side");
  if (!state.items) return;
  side.innerHTML = "";
  const icon = (k) => `<svg viewBox="0 0 24 24">${SIDE_ICONS[k] || SIDE_ICONS.type}</svg>`;
  const addItem = (parent, id, title, iconKey, count, depth = 0) => {
    const b = document.createElement("button");
    b.className = "side-item" + (state.phView === id ? " active" : "");
    b.style.paddingLeft = `${10 + depth * 16}px`;
    b.innerHTML = `${icon(iconKey)}<span class="t"></span><span class="n"></span>`;
    b.querySelector(".t").textContent = title;
    b.querySelector(".n").textContent = count.toLocaleString(LOCALE);
    b.onclick = () => { state.phView = id; state.selected.clear(); renderPhotoSide(); applyFilter(); };
    parent.appendChild(b);
  };
  const section = (title) => {
    const h = document.createElement("div");
    h.className = "side-sec"; h.textContent = title;
    side.appendChild(h);
  };
  for (const [secTitle, entries] of PHOTO_GROUPS) {
    if (!state.lib && secTitle !== t("Library")) continue;
    section(secTitle);
    for (const [id, title, ic, fn] of entries) {
      if (!state.lib && id !== "all" && id !== "local") continue;
      const n = state.items.filter(fn).length;
      if (n || ["all", "local", "fav", "hidden", "trash"].includes(id)) addItem(side, id, title, ic, n);
    }
  }
  if (state.lib && state.lib.albums.length) {
    section(t("Albums"));
    const count = (a) => state.items.filter(groupFilter(`album-${a.id}`)).length;
    const walk = (parent, depth) => {
      for (const f of state.lib.folders.filter((x) => x.parent === parent)) {
        const h = document.createElement("div");
        h.className = "side-folder"; h.style.paddingLeft = `${10 + depth * 16}px`;
        h.innerHTML = `${icon("folder")}<span></span>`; h.lastChild.textContent = f.title;
        side.appendChild(h);
        walk(f.id, depth + 1);
      }
      for (const a of state.lib.albums.filter((x) => x.parent === parent)) addItem(side, `album-${a.id}`, a.title, "album", count(a), depth);
    };
    walk(null, 0);
  }
  if (!state.lib) {
    const m = document.createElement("div");
    m.className = "muted small"; m.innerHTML = `<span class="spinner"></span> ${t("Reading albums and media types…")}`;
    side.appendChild(m);
  }
}

function applyFilter() {
  if (!state.items) return;
  let list = state.items.filter(groupFilter(state.phView));
  const inGroup = list.length, cloud = list.filter((i) => i.cloud).length;
  if (state.filter !== "all") list = list.filter((i) => i.kind === state.filter);
  $("#ph-title").textContent = groupTitle(state.phView);
  const ainfo = $("#ph-album-info");
  ainfo.hidden = !cloud;
  ainfo.textContent = cloud ? t("{n} of these items are only in iCloud (Optimize Storage): they show with ☁ and the thumbnail " +
    "the iPhone keeps, but the original is not on the device and can't be downloaded over the cable.", { n: cloud.toLocaleString(LOCALE) }) : "";
  state.filtered = sortItems(list, state.phSort, state.phGroup === "none" ? null : photoGroup, itemTime, itemBytes);
  state.groupStats = new Map();
  if (state.phGroup !== "none") {
    for (const it of state.filtered) {
      const g = photoGroup(it), s = state.groupStats.get(g) || { n: 0, bytes: 0 };
      s.n++; s.bytes += itemBytes(it);
      state.groupStats.set(g, s);
    }
  }
  const local = state.filtered.filter((i) => !i.cloud);
  $("#ph-count").textContent = t("{n} items ({size}) · {local} on the iPhone ({localSize})", {
    n: inGroup.toLocaleString(LOCALE), size: fmtBytes(state.filtered.reduce((a, i) => a + itemBytes(i), 0)),
    local: (inGroup - cloud).toLocaleString(LOCALE), localSize: fmtBytes(local.reduce((a, i) => a + itemBytes(i), 0)),
  });
  $("#ph-status").textContent = state.filtered.length ? "" : t("No items.");
  $("#ph-grid").innerHTML = "";
  state.rendered = 0;
  state.lastMonth = null;
  state.lastGrid = null;
  renderMore();
  updateSelection();
}

const BATCH = 240;
function renderMore() {
  const wrap = $("#ph-grid");
  const end = Math.min(state.rendered + BATCH, state.filtered.length);
  for (let i = state.rendered; i < end; i++) {
    const it = state.filtered[i];
    const mk = photoGroup(it);
    if (mk !== state.lastMonth || !state.lastGrid) {
      state.lastMonth = mk;
      if (mk) {
        const st = state.groupStats.get(mk);
        const h = document.createElement("div");
        h.className = "month";
        h.innerHTML = `<span></span><span class="muted gstat"></span><button></button>`;
        h.firstChild.textContent = dateGroupLabel(mk, state.phGroup);
        h.children[1].textContent = t("{n} items · {size}", { n: st.n, size: fmtBytes(st.bytes) });
        h.lastChild.textContent = t("Select group");
        h.lastChild.onclick = () => selectMonth(mk);
        wrap.appendChild(h);
      }
      state.lastGrid = document.createElement("div");
      state.lastGrid.className = "grid";
      wrap.appendChild(state.lastGrid);
    }
    state.lastGrid.appendChild(makeTile(it, i));
  }
  state.rendered = end;
}

function makeTile(it, idx) {
  const tile = document.createElement("div");
  tile.className = "tile" + (state.selected.has(it.path) ? " sel" : "") + (it.cloud ? " cloud" : "");
  tile.dataset.idx = idx;
  tile.title = `${it.name} · ${fmtBytes(it.size)}${it.cloud ? " " + t("(only in iCloud)") : ""} · ${new Date(itemTime(it)).toLocaleString(LOCALE)}`;
  const img = document.createElement("img");
  img.loading = "lazy";
  img.decoding = "async";
  img.alt = "";
  img.onload = () => img.classList.add("loaded");
  img.onerror = () => { img.remove(); tile.insertAdjacentHTML("afterbegin", `<div class="ph"></div>`); tile.querySelector(".ph").textContent = it.name; };
  img.src = `/api/devices/${state.udid}/thumb?path=${enc(it.path)}`;
  tile.appendChild(img);
  if (it.kind === "video") tile.insertAdjacentHTML("beforeend", `<span class="badge">▶ ${fmtBytes(it.size)}</span>`);
  else if (it.live || (it.flags & F.LIVE)) tile.insertAdjacentHTML("beforeend", `<span class="badge">LIVE</span>`);
  else if (/\.(heic|heif)$/i.test(it.name)) tile.insertAdjacentHTML("beforeend", `<span class="badge">HEIC</span>`);
  if (it.cloud) tile.insertAdjacentHTML("beforeend", `<span class="cloud-badge" title="${t("Only in iCloud")}">☁</span>`);
  const chk = document.createElement("span");
  chk.className = "chk";
  if (selectable(it)) tile.appendChild(chk);  // iCloud-only items need the iCloud connection
  tile.onclick = (e) => {
    const selecting = state.selected.size > 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.target === chk;
    if (selecting && selectable(it)) toggleSelect(idx, e.shiftKey);
    else if (!selecting) openLightbox(idx);
  };
  return tile;
}

new IntersectionObserver((entries) => {
  if (entries[0].isIntersecting && state.rendered < state.filtered.length) renderMore();
}, { root: $("main"), rootMargin: "800px" }).observe($("#ph-sentinel"));

function toggleSelect(idx, range) {
  if (range && state.lastClicked != null) {
    const [a, b] = [Math.min(state.lastClicked, idx), Math.max(state.lastClicked, idx)];
    for (let i = a; i <= b; i++) if (selectable(state.filtered[i])) state.selected.add(state.filtered[i].path);
  } else {
    const p = state.filtered[idx].path;
    state.selected.has(p) ? state.selected.delete(p) : state.selected.add(p);
  }
  state.lastClicked = idx;
  updateSelection();
}

function selectMonth(mk) {
  const inMonth = state.filtered.filter((i) => photoGroup(i) === mk && selectable(i));
  const all = inMonth.every((i) => state.selected.has(i.path));
  inMonth.forEach((i) => (all ? state.selected.delete(i.path) : state.selected.add(i.path)));
  updateSelection();
}

function updateSelection() {
  $$("#ph-grid .tile").forEach((tile) => tile.classList.toggle("sel", state.selected.has(state.filtered[tile.dataset.idx].path)));
  const n = state.selected.size;
  const bytes = state.items.filter((i) => state.selected.has(i.path)).reduce((a, i) => a + itemBytes(i), 0);
  $("#ph-selinfo").textContent = n ? t("{n} selected · {size}", { n, size: fmtBytes(bytes) }) : (IS_MAC ? t("⌘-click or click the circle to select") : t("Ctrl+click or click the circle to select"));
  $("#ph-export").disabled = !n;
  $("#ph-delete").hidden = !n || !state.canDeletePhotos;
  $("#ph-selnone").hidden = !n;
  $("#ph-grid").classList.toggle("selecting", n > 0);
}

$$("#ph-filter button").forEach((b) => (b.onclick = () => {
  $$("#ph-filter button").forEach((x) => x.classList.toggle("active", x === b));
  state.filter = b.dataset.f;
  applyFilter();
}));
$("#ph-selall").onclick = () => { state.filtered.forEach((i) => selectable(i) && state.selected.add(i.path)); updateSelection(); };
$("#ph-selnone").onclick = () => { state.selected.clear(); updateSelection(); };
$("#ph-rescan").onclick = () => openPhotos(true);
// On the iPhone: deleted by the iPhone itself over PTP (in our test it skipped Recently Deleted).
// Only in iCloud: deleted through iCloud, which moves them to Recently Deleted on every device.
$("#ph-delete").onclick = async () => {
  const sel = state.items.filter((i) => state.selected.has(i.path));
  const local = sel.filter((i) => !i.cloud), cloud = sel.filter((i) => i.cloud && i.guid);
  const bytes = (l) => fmtBytes(l.reduce((a, i) => a + itemBytes(i), 0));
  const live = local.filter((i) => i.live).length;
  const parts = [];
  if (local.length) parts.push(t("{n} on the iPhone ({size}): the iPhone itself deletes them, as in the Photos app — " +
    "in our test, without going through Recently Deleted. With iCloud Photos on, they also disappear from iCloud.",
    { n: local.length, size: bytes(local) }) +
    (live ? " " + t("{n} are Live Photos (the photo and the video go together).", { n: live }) : ""));
  if (cloud.length) parts.push(t("{n} only in iCloud ({size}): they go to Recently Deleted on all " +
    "devices (recoverable for 30 days).", { n: cloud.length, size: bytes(cloud) }));
  if (!await ask(t("Delete {n} item(s) ({size})?", { n: sel.length, size: bytes(sel) }),
      parts.join("\n\n") + "\n\n" + t("Download first whatever you want to keep."), t("Delete"), true)) return;
  const btn = $("#ph-delete"), status = $("#ph-status");
  btn.disabled = true; btn.textContent = t("Deleting…");
  const done = [], problems = [];
  try {
    if (cloud.length) {
      status.innerHTML = `<span class="spinner"></span> ${t("Deleting {n} item(s) in iCloud…", { n: cloud.length })}`;
      const r = await api(icloudUrl("/delete"), { json: { guids: cloud.map((i) => i.guid), confirm: true } });
      const ok = new Set(r.deleted);
      for (const it of cloud) if (ok.has(it.guid)) { it.flags |= F.TRASHED; done.push(it.path); }
      if (r.failed.length) problems.push(t("{n} from iCloud failed ({error})", { n: r.failed.length, error: r.failed[0].error }));
    }
    if (local.length) {
      status.innerHTML = `<span class="spinner"></span> ` + t("Locating {n} item(s) on the iPhone and deleting… " +
        "(this can take up to a minute; keep the iPhone unlocked)", { n: local.length });
      const r = await api(`/api/devices/${state.udid}/photos/delete`, { json: { paths: local.map((i) => i.path), confirm: true } });
      const gone = new Set(r.deleted);
      state.items = state.items.filter((i) => !gone.has(i.path));
      state.scanItems = (state.scanItems || []).filter((i) => !gone.has(i.path));
      done.push(...r.deleted);
      const skipped = r.not_found.length + r.ambiguous.length;
      if (skipped) problems.push(t("{n} on the iPhone could not be located with certainty", { n: skipped }));
    }
  } catch (e) { problems.push(e.message); }
  finally {
    btn.disabled = false; btn.textContent = t("Delete from iPhone"); status.textContent = "";
    state.selected.clear();
    renderPhotoSide();
    applyFilter();
  }
  toast(t("{n} item(s) deleted.", { n: done.length }) + (problems.length ? " " + problems.join("; ") + "." : ""), problems.length > 0);
};

// iCloud originals go straight to the browser's downloads; what is on the iPhone uses the export dialog
function exportItems(items) {
  const cloud = items.filter((i) => i.cloud && i.guid && icloudOk());
  cloud.forEach((it, n) => setTimeout(() => {
    const a = document.createElement("a");
    a.href = icloudUrl(`/${enc(it.guid)}/original?download=true`);
    document.body.appendChild(a); a.click(); a.remove();
  }, n * 800));
  if (cloud.length) toast(t("Downloading {n} original(s) from iCloud ({size}) to the browser's downloads folder…",
    { n: cloud.length, size: fmtBytes(cloud.reduce((a, i) => a + i.size, 0)) }), false);
  const local = items.filter((i) => !i.cloud).map((i) => i.path);
  if (local.length) exportDialog(local);
}
$("#ph-export").onclick = () => exportItems(state.items.filter((i) => state.selected.has(i.path)));
$("#ph-export-all").onclick = () => exportDialog(state.filtered.filter((i) => !i.cloud).map((i) => i.path));

/* lightbox */
let lbIdx = 0;
function openLightbox(idx) {
  lbIdx = idx;
  const it = state.filtered[idx];
  const body = $("#lb-body");
  $$("video", body).forEach(stopVideo);
  body.innerHTML = "";
  body.onmouseenter = body.onmouseleave = null;
  const viaICloud = it.cloud && it.guid && icloudOk();
  $("#lb-download").hidden = it.cloud && !viaICloud;
  $("#lb-download").textContent = viaICloud ? t("Download original from iCloud") : t("Download");
  $("#lb-delete").hidden = !viaICloud;
  if (viaICloud) {
    openICloudItem(body, it, idx);
    return;
  }
  if (it.cloud) {
    // the original is only in iCloud: show the biggest thumbnail the iPhone keeps
    const img = document.createElement("img");
    img.src = `/api/devices/${state.udid}/thumb?full=true&path=${enc(it.path)}`;
    img.onerror = () => { body.textContent = t("No preview on the iPhone."); };
    body.appendChild(img);
    $("#lb-name").textContent = `${it.name} · ${t("☁ only in iCloud (reduced preview — connect iCloud to see the original)")} · ` +
      new Date(itemTime(it)).toLocaleString(LOCALE);
    $("#lightbox").hidden = false;
    return;
  }
  const url = `/api/devices/${state.udid}/file?path=${enc(it.path)}`;
  if (it.kind === "video") {
    openVideo(body, idx, {
      info: `/api/devices/${state.udid}/video/info?path=${enc(it.path)}`,
      stream: (sec) => `/api/devices/${state.udid}/video?path=${enc(it.path)}&t=${sec}`,
      direct: url,
    });
  } else {
    const img = document.createElement("img");
    img.src = /\.(jpe?g|png|gif|webp)$/i.test(it.name) ? url : `/api/devices/${state.udid}/preview?path=${enc(it.path)}`;
    body.textContent = t("Loading…");
    img.onload = () => {
      body.textContent = "";
      body.appendChild(img);
      if (it.live) {
        // hovering a Live Photo plays its motion part, like the Photos app
        const v = document.createElement("video");
        v.src = `/api/devices/${state.udid}/file?path=${enc(it.live)}`;
        v.muted = true; v.playsInline = true; v.hidden = true;
        v.onended = () => { v.hidden = true; img.hidden = false; };
        body.onmouseenter = () => { if (v.readyState >= 2 || v.networkState !== 3) { img.hidden = true; v.hidden = false; v.currentTime = 0; v.play().catch(() => { v.hidden = true; img.hidden = false; }); } };
        body.onmouseleave = () => { v.pause(); v.hidden = true; img.hidden = false; };
        body.appendChild(v);
      }
    };
    img.onerror = () => { body.textContent = t("Couldn't open the image."); };
  }
  $("#lb-name").textContent = `${it.name}${it.live ? " · " + t("Live Photo (hover to play)") : ""} · ${fmtBytes(itemBytes(it))} · ${new Date(itemTime(it)).toLocaleString(LOCALE)}`;
  $("#lightbox").hidden = false;
}
// Convert to WebM when the embedded Qt browser cannot decode the original.
const fmtTime = (s) => { s = Math.max(0, Math.floor(s)); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60;
  return `${h ? h + ":" + String(m).padStart(2, "0") : m}:${String(s % 60).padStart(2, "0")}`; };
// src: {info: URL of the probe, stream: (sec) => URL of the conversion from sec s, direct: URL of the file}
async function openVideo(body, idx, src) {
  body.innerHTML = `<div class="vwrap"><video autoplay controls playsinline></video>
    <div class="vbar" hidden><input type="range" min="0" step="1" value="0"><span class="vt muted"></span></div>
    <div class="vmsg muted"></div></div>`;
  const v = $("video", body), bar = $(".vbar", body), range = $("input", bar), label = $(".vt", bar), msg = $(".vmsg", body);
  msg.textContent = t("Preparing the video…");
  let info;
  try { info = await api(src.info); }
  catch { info = { direct: false, duration: 0 }; }
  if (lbIdx !== idx || $("#lightbox").hidden) return;
  const convert = () => {
    v.onerror = () => { msg.textContent = t("Couldn't convert this video. Download it to watch."); };
    v.controls = false;
    v.onclick = () => (v.paused
      ? v.play().catch(() => { msg.textContent = t("Click the video to pause · use the bar to skip"); })
      : v.pause());
    bar.hidden = false;
    range.max = Math.max(1, Math.floor(info.duration || 0));
    let offset = 0, dragging = false;
    const show = (sec) => (label.textContent = `${fmtTime(sec)} / ${fmtTime(info.duration || 0)}`);
    const play = (sec) => {
      offset = sec;
      msg.textContent = t("Converting the video ({codec} {w}×{h}) for playback…",
        { codec: info.codec?.toUpperCase() || "", w: info.width || "", h: info.height || "" });
      stopVideo(v);
      v.oncanplay = () => v.play().catch(() => {
        msg.textContent = t("Click the video to pause · use the bar to skip");
      });
      v.src = src.stream(sec);
    };
    v.onplaying = () => { msg.textContent = t("Click the video to pause · use the bar to skip"); };
    v.ontimeupdate = () => { const sec = offset + v.currentTime; if (!dragging) range.value = sec; show(sec); };
    range.oninput = () => { dragging = true; show(Number(range.value)); };
    range.onchange = () => { dragging = false; play(Number(range.value)); };
    show(0);
    play(0);
  };
  if (info.direct && v.canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"')) {
    msg.textContent = "";
    v.onerror = convert;
    v.src = src.direct;
  } else {
    convert();
  }
}

// Abort a video's download: just removing the element can leave its request (and the server's
// conversion) running
function stopVideo(v) {
  if (!v || !v.getAttribute("src")) return;
  v.pause();
  v.removeAttribute("src");
  v.load();
}

function closeLightbox() {
  $$("#lb-body video").forEach(stopVideo);
  $("#lightbox").hidden = true;
  $("#lb-body").innerHTML = "";
}
$("#lb-close").onclick = closeLightbox;
$("#lb-prev").onclick = () => lbIdx > 0 && openLightbox(lbIdx - 1);
$("#lb-next").onclick = () => lbIdx < state.filtered.length - 1 && openLightbox(lbIdx + 1);
$("#lb-download").onclick = () => {
  const it = state.filtered[lbIdx];
  if (it.cloud && it.guid && icloudOk()) {  // straight from iCloud to the browser's downloads
    const a = document.createElement("a");
    a.href = icloudUrl(`/${enc(it.guid)}/original?download=true`);
    document.body.appendChild(a); a.click(); a.remove();
    toast(t("Downloading {name} from iCloud ({size}) to the downloads folder…", { name: it.name, size: fmtBytes(it.size) }), false);
    return;
  }
  exportDialog([it.path]);
};
$("#lb-delete").onclick = async () => {
  const it = state.filtered[lbIdx];
  if (!await ask(t("Delete {name} from iCloud?", { name: it.name }), t("It goes to \"Recently Deleted\" on all your devices " +
      "(recoverable for 30 days in the Photos app or on icloud.com)."), t("Delete from iCloud"), true)) return;
  try {
    const r = await api(icloudUrl("/delete"), { json: { guids: [it.guid], confirm: true } });
    if (r.failed.length) throw new Error(r.failed[0].error);
    it.flags |= F.TRASHED;  // the Photos database on the iPhone catches up when it syncs
    toast(t("{name} moved to Recently Deleted.", { name: it.name }), false);
    closeLightbox();
    renderPhotoSide();
    applyFilter();
  } catch (e) { toast(e.message); }
};

/* iCloud: originals of items that are not on the iPhone */
// each iPhone has its own iCloud account: every iCloud route is under the selected device
state.icloud = { state: "logged_out" };
const icloudOk = () => state.icloud.state === "ok";
const icloudUrl = (path) => `/api/devices/${enc(state.udid)}/icloud${path}`;

function openICloudItem(body, it, idx) {
  const when = new Date(itemTime(it)).toLocaleString(LOCALE);
  $("#lb-name").textContent = `${it.name} · ${t("☁ iCloud original")} · ${fmtBytes(it.size)} · ${when}`;
  $("#lightbox").hidden = false;
  const g = icloudUrl(`/${enc(it.guid)}`);
  if (it.kind === "video") {
    openVideo(body, idx, { info: `${g}/info`, stream: (sec) => `${g}/video?t=${sec}`, direct: `${g}/playable` });
    return;
  }
  body.textContent = t("Downloading the original from iCloud…");
  const img = document.createElement("img");
  // JPEG/PNG/GIF show as they are; HEIC/DNG are converted by the server
  img.src = /\.(jpe?g|png|gif|webp)$/i.test(it.name) ? `${g}/original` : `${g}/preview`;
  img.onload = () => { if (lbIdx === idx) { body.textContent = ""; body.appendChild(img); } };
  img.onerror = () => { if (lbIdx === idx) body.textContent = t("Couldn't open the original in iCloud."); };
}

async function refreshICloud() {
  const was = icloudOk(), udid = state.udid;
  let st = { state: "logged_out" };
  if (udid) try { st = await api(icloudUrl("/status")); } catch {}
  if (udid !== state.udid) return;  // another iPhone was selected meanwhile
  state.icloud = st;
  renderICloudBtn();
  if (was !== icloudOk() && state.view === "photos") {  // iCloud items just became (un)selectable
    if (!icloudOk()) state.items?.forEach((i) => i.cloud && state.selected.delete(i.path));
    applyFilter();
  }
}
// "checking" while a newly selected iPhone's account is looked up: never another iPhone's account meanwhile
function renderICloudBtn() {
  const b = $("#ic-btn"), checking = state.icloud.state === "checking";
  b.disabled = checking;
  b.innerHTML = checking ? '<span class="spinner"></span> ' : "";
  b.append(checking ? t("Checking iCloud…") : icloudOk() ? `☁ iCloud: ${state.icloud.apple_id}` : t("☁ Connect iCloud"));
  b.classList.toggle("connected", icloudOk());
}
// what can be selected (downloaded/deleted): items on the iPhone, and iCloud-only ones once connected
const selectable = (it) => !it.cloud || (!!it.guid && icloudOk());

// status line of the sign-in dialog: grey while working, red only for errors
function icMsg(text, kind = "info") {
  const el = $("#ic-err");
  el.className = "ic-msg" + (kind === "error" ? " error" : "");
  el.innerHTML = kind === "busy" ? `<span class="spinner"></span> ` : "";
  el.append(text);
}
function icShowStep() {
  $("#ic-step-login").hidden = icloudOk() || state.icloud.state === "need_2fa";
  $("#ic-step-code").hidden = state.icloud.state !== "need_2fa";
  $("#ic-step-ok").hidden = !icloudOk();
  $("#ic-account").textContent = state.icloud.apple_id || "";
  const focus = state.icloud.state === "need_2fa" ? "#ic-code" : icloudOk() ? null : ($("#ic-id").value ? "#ic-pass" : "#ic-id");
  if (focus) setTimeout(() => $(focus).focus(), 0);
}
$("#ic-btn").onclick = () => {
  icMsg("");
  if (!$("#ic-id").value && state.icloud.apple_id) $("#ic-id").value = state.icloud.apple_id;
  $("#dlg-icloud").showModal();
  icShowStep();
};
// Enter submits the current step (the dialog form would otherwise close on its first button)
$("#dlg-icloud form").addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.target.tagName !== "INPUT") return;
  e.preventDefault();
  if (!$("#ic-step-code").hidden) $("#ic-verify").click();
  else if (!$("#ic-step-login").hidden) $("#ic-login").click();
});
$("#ic-eye").onclick = () => {
  const p = $("#ic-pass"), show = p.type === "password";
  p.type = show ? "text" : "password";
  $("#ic-eye").classList.toggle("on", show);
  $("#ic-eye").title = show ? t("Hide password") : t("Show password");
  p.focus();
};
$("#ic-login").onclick = async () => {
  const btn = $("#ic-login");
  if (!$("#ic-id").value.trim() || !$("#ic-pass").value) { icMsg(t("Enter the Apple ID and the password."), "error"); return; }
  btn.disabled = true; icMsg(t("Connecting to Apple…"), "busy");
  try {
    state.icloud = await api(icloudUrl("/login"), { json: { apple_id: $("#ic-id").value, password: $("#ic-pass").value } });
    $("#ic-pass").value = "";  // not kept anywhere
    $("#ic-pass").type = "password"; $("#ic-eye").classList.remove("on");
    icMsg(state.icloud.state === "need_2fa" ? t("Password accepted.") : "");
    icShowStep();
    if (icloudOk()) { $("#dlg-icloud").close(); toast(t("iCloud connected."), false); }
  } catch (e) { icMsg(e.message, "error"); }
  finally { btn.disabled = false; refreshICloud(); }
};
$("#ic-verify").onclick = async () => {
  const btn = $("#ic-verify");
  if (!/^\d{6}$/.test($("#ic-code").value.trim())) { icMsg(t("Enter the 6-digit code."), "error"); return; }
  btn.disabled = true; icMsg(t("Verifying the code…"), "busy");
  try {
    state.icloud = await api(icloudUrl("/2fa"), { json: { code: $("#ic-code").value } });
    $("#ic-code").value = "";
    $("#dlg-icloud").close();
    toast(t("iCloud connected."), false);
  } catch (e) {
    icMsg(e.message, "error");
    await refreshICloud();
    icShowStep();  // e.g. back to the password if Apple ended the attempt
  }
  finally { btn.disabled = false; refreshICloud(); }
};
// leaving the code step (Back, Cancel, Esc) abandons that sign-in: the next try starts from the password
async function icCancelCode() {
  if (state.icloud.state !== "need_2fa") return;
  state.icloud = { state: "logged_out" };
  $("#ic-code").value = "";
  try { await api(icloudUrl("/cancel"), { method: "POST" }); } catch {}
}
$("#ic-back").onclick = async () => {
  await icCancelCode();
  icMsg("");
  icShowStep();
};
$("#dlg-icloud").addEventListener("close", async () => {
  if (state.icloud.state !== "need_2fa") return;
  await icCancelCode();
  refreshICloud();
});
$("#ic-logout").onclick = async () => {
  await api(icloudUrl("/logout"), { method: "POST" });
  $("#dlg-icloud").close();
  refreshICloud();
};
refreshICloud();
document.addEventListener("keydown", (e) => {
  if ($("#lightbox").hidden) return;
  if (e.key === "Escape") closeLightbox();
  if (e.key === "ArrowLeft") $("#lb-prev").click();
  if (e.key === "ArrowRight") $("#lb-next").click();
});

/* export */
let exportPaths = [];
async function exportDialog(paths) {
  exportPaths = paths;
  $("#ex-count").textContent = paths.length === 1 ? t("1 item") : t("{n} items", { n: paths.length });
  if (!$("#ex-dest").value) {
    const d = await api("/api/defaults");
    const name = (current()?.name || "iPhone").replace(/[\\/:*?"<>|]/g, "_");
    $("#ex-dest").value = `${d.photos_dest}${d.sep}${name}`;
  }
  $("#dlg-export").showModal();
}
$("#ex-browse").onclick = async () => {
  const r = await api("/api/pick/folder", { method: "POST" });
  if (r.path) $("#ex-dest").value = r.path;
};
$("#dlg-export").onclose = async () => {
  if ($("#dlg-export").returnValue !== "ok") return;
  try {
    const job = await api(`/api/devices/${state.udid}/photos/download`, {
      json: { paths: exportPaths, dest: $("#ex-dest").value, convert_heic: $("#ex-heic").checked, by_month: $("#ex-month").checked, include_live: $("#ex-live").checked },
    });
    job.kind = "photos";
    state.jobs.set(job.id, job);
    renderTray();
  } catch (e) { toast(e.message); }
};

/* ---------------- transfer tray (photo exports + ipsw downloads) ---------------- */

function renderTray() {
  const tray = $("#tray");
  $$(".tjob[data-id]", tray).forEach((el) => { if (!state.jobs.has(el.dataset.id)) el.remove(); });
  for (const job of state.jobs.values()) {
    let el = $(`.tjob[data-id="${job.id}"]`, tray);
    if (!el) {
      el = document.createElement("div");
      el.className = "tjob";
      el.dataset.id = job.id;
      el.innerHTML = `<div class="t"><span class="n"></span><span class="p muted"></span></div><div class="bar"><div></div></div><div class="s"></div><div class="a"></div>`;
      tray.appendChild(el);
    }
    const pct = job.kind === "backup" ? job.percent || 0
      : job.bytes_total ? (job.bytes_done / job.bytes_total) * 100 : (job.total ? (job.done / job.total) * 100 : 0);
    $(".bar > div", el).style.width = `${Math.min(100, pct)}%`;
    $(".p", el).textContent = `${Math.floor(pct)}%`;
    const running = job.status === "running" || job.status === "verifying";
    if (job.kind === "photos") {
      const fileNo = Math.min(job.done + (running && job.current ? 1 : 0), job.total);
      $(".n", el).textContent = running ? t("Downloading {i}/{n}", { i: fileNo, n: job.total })
        : job.status === "done" ? t("{n} items downloaded", { n: job.total })
        : job.status === "cancelled" ? t("Cancelled · {i}/{n} downloaded", { i: job.done, n: job.total }) : t("Error");
      if (running) {
        const left = job.speed ? (job.bytes_total - job.bytes_done) / job.speed : 0;
        $(".s", el).textContent =
          `${job.current || ""}${job.current ? " · " + t("{done} of {total}", { done: fmtBytes(job.current_done), total: fmtBytes(job.current_size) }) : ""}\n` +
          t("Total: {done} of {total}", { done: fmtBytes(job.bytes_done), total: fmtBytes(job.bytes_total) }) +
          (job.speed ? ` · ${fmtBytes(job.speed)}/s · ${fmtEta(left)}` : "");
      } else {
        $(".s", el).textContent = (job.failed?.length ? t("{n} failed", { n: job.failed.length }) + " · " : "") + job.dest;
      }
    } else if (job.kind === "backup") {
      $(".n", el).textContent = job.title;
      $(".s", el).textContent = backupJobText(job);
    } else {
      $(".n", el).textContent = job.status === "verifying" ? t("Verifying IPSW…") : running ? t("Downloading IPSW") : job.status === "done" ? t("IPSW downloaded") : job.status === "cancelled" ? t("Cancelled") : t("Download error");
      $(".s", el).textContent = job.error || t("{done} of {total}", { done: fmtBytes(job.bytes_done), total: fmtBytes(job.bytes_total) }) + (job.speed ? ` · ${fmtBytes(job.speed)}/s` : "");
    }
    const a = $(".a", el);
    // rebuild the buttons only when the job changes state; replacing them on every poll
    // swallowed clicks that landed between two renders
    const mode = running ? "running" : job.status;
    if (a.dataset.mode === mode) continue;
    a.dataset.mode = mode;
    a.innerHTML = "";
    if (running) {
      const b = document.createElement("button"); b.className = "btn small ghost"; b.textContent = t("Cancel");
      b.onclick = async () => {
        b.disabled = true; b.textContent = t("Cancelling…");
        try { await api(`/api/jobs/${job.id}/cancel`, { method: "POST" }); }
        catch (e) { b.disabled = false; b.textContent = t("Cancel"); toast(e.message); }
      };
      a.appendChild(b);
    } else {
      if (job.kind === "backup" && job.status === "done" && job.action === "backup") {
        const o = document.createElement("button"); o.className = "btn small"; o.textContent = t("Open folder");
        o.onclick = () => api("/api/open-folder", { json: { path: state.backups?.root || "" } });
        a.appendChild(o);
      }
      if (job.kind === "photos" && job.status === "done") {
        const o = document.createElement("button"); o.className = "btn small"; o.textContent = t("Open folder");
        o.onclick = () => api("/api/open-folder", { json: { path: job.dest } });
        a.appendChild(o);
      }
      const c = document.createElement("button"); c.className = "btn small ghost"; c.textContent = t("Close");
      c.onclick = () => { state.jobs.delete(job.id); renderTray(); };
      a.appendChild(c);
    }
  }
  tray.hidden = tray.children.length === 0;
}

async function pollJobs() {
  for (const job of state.jobs.values()) {
    if (!["running", "verifying"].includes(job.status)) continue;
    try {
      const fresh = await api(`/api/jobs/${job.id}`);
      const wasRunning = job.status !== "done";
      Object.assign(job, fresh);
      if (job.kind === "ipsw" && wasRunning && job.status === "done" && state.view === "update") loadFirmwares();
      if (job.kind === "backup" && job.status !== "running") backupJobEnded(job);
    } catch {}
  }
  renderTray();
  if (state.view === "backups") renderBackupStatus();
  if (state.view === "update") renderFwProgress();
}
setInterval(pollJobs, 800);

/* ---------------- apps ---------------- */

state.apps = [];
state.appsFor = null;

async function openApps(force = false) {
  const udid = state.udid;
  if (state.appsFor === udid && !force) { renderApps(); return; }
  state.appsFor = udid;
  $("#ap-status").textContent = t("Reading installed apps…");
  $("#ap-table tbody").innerHTML = "";
  let r;
  try {
    r = await api(`/api/devices/${udid}/apps${force ? "?refresh=true" : ""}`);
  } catch (e) {
    state.appsFor = null;
    $("#ap-status").textContent = t("Error reading the apps: {error}", { error: e.message });
    return;
  }
  if (state.udid !== udid) return;
  state.apps = r.apps;
  $("#ap-status").textContent = "";
  await loadBackups(true);
  renderApps();
  // sizes take the iPhone about a minute: fill them in when ready
  while (r.sizes === "computing" && state.appsFor === udid) {
    $("#ap-status").textContent = t("Calculating the size of each app (takes about 1 minute)…");
    await new Promise((res) => setTimeout(res, 3000));
    try { r = await api(`/api/devices/${udid}/apps`); } catch { break; }
  }
  if (state.appsFor !== udid) return;
  state.apps = r.apps;
  $("#ap-status").textContent = r.sizes === "error" ? t("Couldn't calculate the sizes.") : "";
  if (state.view === "apps") renderApps();
}

function renderApps() {
  const q = $("#ap-search").value.trim().toLowerCase();
  const [field, dir] = $("#ap-sort").value.split("-");
  const total = (a) => (a.app_size ?? 0) + (a.data_size ?? 0);
  const key = { name: (a) => a.name.toLowerCase(), total, data: (a) => a.data_size, app: (a) => a.app_size }[field];
  const list = state.apps.filter((a) => !q || a.name.toLowerCase().includes(q) || a.bundle.toLowerCase().includes(q));
  list.sort((a, b) => { const x = key(a), y = key(b); return (x < y ? -1 : x > y ? 1 : 0) * (dir === "asc" ? 1 : -1); });
  const sizesReady = state.apps.length && state.apps[0].app_size != null;
  $("#ap-count").textContent = t("{n} apps", { n: state.apps.length }) + (sizesReady ? ` · ${fmtBytes(state.apps.reduce((s, a) => s + total(a), 0))}` : "");
  const tbody = $("#ap-table tbody");
  tbody.innerHTML = "";
  for (const a of list) {
    const tr = document.createElement("tr");
    tr.innerHTML = `<td class="ico"><img alt="" loading="lazy"></td><td><div class="aname"></div><div class="muted small bundle"></div></td>
      <td class="muted"></td><td class="num"></td><td class="num"></td><td class="num"><b></b></td><td class="act"></td>`;
    const img = tr.querySelector("img");
    img.src = `/api/devices/${state.udid}/apps/${enc(a.bundle)}/icon`;
    img.onerror = () => img.remove();
    tr.querySelector(".aname").textContent = a.name;
    tr.querySelector(".bundle").textContent = a.bundle;
    tr.children[2].textContent = a.version || "";
    const sized = a.app_size != null;
    tr.children[3].textContent = sized ? fmtBytes(a.app_size) : "…";
    tr.children[4].textContent = sized ? fmtBytes(a.data_size) : "…";
    tr.children[5].firstChild.textContent = sized ? fmtBytes(total(a)) : "…";
    if (a.file_sharing) {
      const b = document.createElement("button");
      b.className = "btn small"; b.textContent = t("Files");
      b.onclick = () => { state.fsRoot = `app:${a.bundle}`; state.fsPath = "/"; showView("files"); };
      tr.lastChild.appendChild(b);
    }
    const bk = document.createElement("button");
    bk.className = "btn small"; bk.textContent = t("Back up");
    bk.title = t("Saves this app's data (documents, settings, chats…) to restore it later");
    bk.onclick = () => startBackup([`app:${a.bundle}`]);
    tr.lastChild.appendChild(bk);
    const snap = latestSnapshot((sn) => sn.kind === "app" && sn.bundle === a.bundle);
    if (snap) {
      const rs = document.createElement("button");
      rs.className = "btn small ghost"; rs.textContent = t("Restore…");
      rs.title = t("Backed up {date}", { date: fmtDate(snap.date) });
      rs.onclick = () => restoreSnapshot(snap);
      tr.lastChild.appendChild(rs);
    }
    const del = document.createElement("button");
    del.className = "btn small ghost danger"; del.textContent = t("Remove");
    del.onclick = () => uninstallApp(a, del);
    tr.lastChild.appendChild(del);
    tbody.appendChild(tr);
  }
}
async function uninstallApp(a, btn) {
  const body = a.data_size != null
    ? t("Deletes the app and {size} of data, like deleting it on the Home Screen. This can't be undone " +
      "(unless the data is in a backup or in the app's cloud).", { size: fmtBytes(a.data_size) })
    : t("Deletes the app and all its data, like deleting it on the Home Screen. This can't be undone " +
      "(unless the data is in a backup or in the app's cloud).");
  if (!await ask(t("Remove \"{name}\" from the iPhone?", { name: a.name }), body, t("Remove app"), true)) return;
  btn.disabled = true; btn.textContent = t("Removing…");
  try {
    await api(`/api/devices/${state.udid}/apps/${enc(a.bundle)}/uninstall`, { json: { confirm: true } });
    state.apps = state.apps.filter((x) => x.bundle !== a.bundle);
    toast(t("{name} removed.", { name: a.name }), false);
    renderApps();
  } catch (e) {
    toast(e.message);
    btn.disabled = false; btn.textContent = t("Remove");
  }
}
$("#ap-search").oninput = renderApps;
$("#ap-sort").onchange = renderApps;
$("#ap-refresh").onclick = () => openApps(true);

/* ---------------- backups ---------------- */

state.backups = null;
state.backupInfo = {};  // udid -> {will_encrypt}
const BK_ITEMS = [
  ["messages", "Messages", "💬"], ["contacts", "Contacts", "👤"], ["call_history", "Call history", "📞"],
  ["notes", "Notes", "📝"], ["calendar", "Calendar", "📅"], ["safari", "Safari bookmarks", "🔖"],
];
const fmtDate = (ts) => new Date(ts * 1000).toLocaleString(LOCALE, { dateStyle: "medium", timeStyle: "short" });
const latestSnapshot = (pred) => (state.backups?.snapshots || []).find((s) => s.udid === state.udid && pred(s));
const backupBusy = () => [...state.jobs.values()].some((j) => j.kind === "backup" && j.status === "running");

async function loadBackups(quiet = false) {
  try {
    state.backups = await api("/api/backups");
  } catch (e) {
    if (!quiet) $("#bk-status").textContent = t("Couldn't read the backups: {error}", { error: e.message });
  }
  // a backup started before the page was reloaded: show it in the tray again
  const job = state.backups?.job;
  if (job && job.status === "running" && !state.jobs.has(job.id)) { state.jobs.set(job.id, job); renderTray(); }
}

async function openBackups() {
  const udid = state.udid;
  $("#bk-status").textContent = t("Reading backups…");
  await loadBackups();
  if (state.udid !== udid) return;
  $("#bk-status").textContent = "";
  renderBackups();
  delete state.backupInfo[udid];
  try { state.backupInfo[udid] = await api(`/api/devices/${udid}/backup/info`); }
  catch (e) { if (state.udid === udid && state.view === "backups") toast(e.message); }
  if (state.udid === udid && state.view === "backups") renderBackups();
}

function renderBackupStatus() {
  const box = $("#bk-progress");
  const jobs = [...state.jobs.values()].filter((j) => j.kind === "backup" && j.udid === state.udid);
  const job = jobs.at(-1);
  box.hidden = !job;
  if (!job) return;
  $("#bk-progress-text").textContent = job.title + " · " + backupJobText(job);
  const bar = $("#bk-progress-bar");
  bar.hidden = job.status !== "running";
  if ((job.phase === "backup" && job.percent > 0) || job.phase === "restore") bar.value = job.percent || 0;
  else bar.removeAttribute("value");
}

function renderBackups() {
  renderBackupStatus();
  const b = state.backups;
  if (!b) return;
  $("#bk-where").textContent = t("Saved in {path}", { path: b.root })
    + (b.free != null ? " · " + t("{size} free", { size: fmtBytes(b.free) }) : "");
  const mine = b.full.find((f) => f.udid === state.udid);
  const last = $("#bk-last");
  last.textContent = mine
    ? t("Last backup: {date} · iOS {ios} · {size}", { date: fmtDate(mine.date), ios: mine.ios || "?", size: fmtBytes(mine.size) })
      + (mine.encrypted ? " · " + t("encrypted") : "") + (mine.complete ? "" : " · " + t("didn't finish"))
    : t("This iPhone hasn't been backed up by this app yet.");
  last.classList.toggle("muted", !(mine && mine.complete));
  const busy = backupBusy();
  $("#bk-full").disabled = busy;
  $("#bk-full").textContent = mine ? t("Update backup") : t("Back up now");
  $("#bk-restore-full").disabled = busy || !b.full.some((f) => f.complete);
  const info = state.backupInfo[state.udid];
  $("#bk-encrypt").checked = !!info?.will_encrypt;
  $("#bk-encrypt").disabled = !info || busy;

  const items = $("#bk-items");
  items.innerHTML = "";
  for (const [key, name, emoji] of BK_ITEMS) {
    const row = document.createElement("div");
    row.className = "bk-item";
    row.innerHTML = `<span class="bk-emoji"></span><div class="grow"><div class="bk-name"></div><div class="muted small"></div></div>`;
    row.querySelector(".bk-emoji").textContent = emoji;
    row.querySelector(".bk-name").textContent = t(name);
    const snap = latestSnapshot((s) => s.kind === key);
    row.querySelector(".small").textContent = snap ? t("Backed up {date}", { date: fmtDate(snap.date) })
      : key === "call_history" && info && !info.will_encrypt ? t("Enable encrypted backups to back up call history.") : t("Not backed up yet");
    const go = document.createElement("button");
    go.className = "btn small"; go.textContent = t("Back up");
    go.disabled = busy || (key === "call_history" && !info?.will_encrypt);
    if (key === "call_history" && !info?.will_encrypt) go.title = t("Enable encrypted backups to back up call history.");
    go.onclick = () => startBackup([key]);
    row.appendChild(go);
    if (snap) {
      const rs = document.createElement("button");
      rs.className = "btn small ghost"; rs.textContent = t("Restore…"); rs.disabled = busy;
      rs.onclick = () => restoreSnapshot(snap);
      row.appendChild(rs);
    }
    items.appendChild(row);
  }

  const tbody = $("#bk-table tbody");
  tbody.innerHTML = "";
  const rows = [
    ...b.full.map((f) => ({ ...f, label: t("Entire iPhone"), full: true })),
    ...b.snapshots.map((s) => ({ ...s, label: s.kind === "app" ? t("App: {name}", { name: s.name }) : t(s.name), full: false })),
  ];
  if (!rows.length) {
    tbody.innerHTML = `<tr><td colspan="5" class="muted"></td></tr>`;
    tbody.querySelector("td").textContent = t("No backups yet.");
  }
  for (const r of rows) {
    const tr = document.createElement("tr");
    tr.innerHTML = `<td><b></b><div class="muted small"></div></td><td></td><td></td><td class="num"></td><td class="act"></td>`;
    tr.querySelector("b").textContent = r.label;
    tr.querySelector("div").textContent = [r.encrypted ? t("encrypted") : "", r.full && !r.complete ? t("didn't finish") : "",
      !r.full && r.files != null ? t("{n} files", { n: r.files }) : ""].filter(Boolean).join(" · ");
    tr.children[1].textContent = `${(r.full ? r.name : r.device_name) || ""} · iOS ${r.ios || "?"}`;
    tr.children[2].textContent = fmtDate(r.date);
    tr.children[3].textContent = fmtBytes(r.size);
    const act = tr.lastChild;
    if (r.full ? r.complete : r.udid === state.udid) {
      const rs = document.createElement("button");
      rs.className = "btn small"; rs.textContent = t("Restore…"); rs.disabled = busy;
      rs.onclick = () => r.full ? restoreFull(r) : restoreSnapshot(r);
      act.appendChild(rs);
    }
    const del = document.createElement("button");
    del.className = "btn small ghost danger"; del.textContent = t("Delete"); del.disabled = busy;
    del.onclick = async () => {
      if (!await ask(t("Delete this backup?"), t("{what} from {date} ({size}) is deleted from this computer. The iPhone isn't touched.",
        { what: r.label, date: fmtDate(r.date), size: fmtBytes(r.size) }), t("Delete"), true)) return;
      try { await api("/api/backups/delete", { json: { path: r.path, confirm: true } }); await openBackups(); }
      catch (e) { toast(e.message); }
    };
    act.appendChild(del);
    tbody.appendChild(tr);
  }
}

// Password prompt for encrypted backups: resolves to the password, or null if cancelled
function askPassword(title, body, okLabel = t("Continue")) {
  const dlg = $("#dlg-pass");
  $("#pass-title").textContent = title;
  $("#pass-body").textContent = body;
  $("#pass-input").value = "";
  $("#pass-ok").textContent = okLabel;
  dlg.returnValue = "";
  dlg.showModal();
  $("#pass-input").focus();
  return new Promise((resolve) => {
    dlg.onclose = () => resolve(dlg.returnValue === "ok" && $("#pass-input").value ? $("#pass-input").value : null);
  });
}

// Enter submits the form with its first button (Cancel): make it mean Continue
$("#pass-input").onkeydown = (e) => {
  if (e.key === "Enter") { e.preventDefault(); $("#dlg-pass").close("ok"); }
};

const askBackupPassword = () => askPassword(t("Backup password"),
  t("This iPhone encrypts its backups. Enter the backup password (the one chosen when encryption was turned on, " +
    "not the iPhone's passcode)."));

async function startBackup(items, udid = state.udid) {
  if (items.length) {
    try { state.backupInfo[udid] = await api(`/api/devices/${udid}/backup/info`); }
    catch (e) { toast(e.message); return; }
  }
  // partial backups read the (encrypted) backup's file list, which needs the password
  let password = "";
  if (items.length && state.backupInfo[udid]?.will_encrypt) {
    password = await askBackupPassword();
    if (password === null) return;
  }
  const first = !state.backups?.full.some((f) => f.udid === udid);
  try {
    const job = await api(`/api/devices/${udid}/backup`, { json: { items, password } });
    state.jobs.set(job.id, job);
    renderTray();
    if (state.view === "backups") renderBackups();
    toast(first ? t("Keep the iPhone connected and unlocked. The first backup can take a long time; the next ones only copy what changed.")
      : t("Keep the iPhone connected and unlocked until the backup finishes."), false);
  } catch (e) { toast(e.message); }
}

async function startRestore(payload, needsPassword, title, body) {
  if (!await ask(title, body, t("Restore"), true)) return;
  let password = "";
  if (needsPassword) {
    password = await askBackupPassword();
    if (password === null) return;
  }
  try {
    const job = await api(`/api/devices/${state.udid}/restore`, { json: { ...payload, password, confirm: true } });
    state.jobs.set(job.id, job);
    renderTray();
    if (state.view === "backups") renderBackups();
  } catch (e) { toast(e.message); }
}

function restoreFull(r) {
  const other = r.udid !== state.udid ? t(" (a backup of another iPhone: {name})", { name: r.name || r.udid }) : "";
  return startRestore({ source: r.udid }, r.encrypted, t("Restore the entire iPhone?"),
    t("Everything on {device} is replaced by the backup of {date}, iOS {ios}{other}. Anything newer on the iPhone is lost. " +
      "Turn off Find My first and keep the cable connected; the iPhone restarts at the end.",
      { device: current()?.name || "iPhone", date: fmtDate(r.date), ios: r.ios || "?", other }));
}

function restoreSnapshot(s) {
  const what = s.kind === "app" ? s.name : t(s.name);
  return startRestore({ snapshot: s.id }, s.encrypted || !!state.backupInfo[state.udid]?.will_encrypt,
    t("Restore {what} from {date}?", { what, date: fmtDate(s.date) }),
    t("{what} goes back to how it was on {date}; what changed in it since then is lost. Everything else stays as it is now: " +
      "the iPhone is backed up first, then restored with only this part replaced. Turn off Find My first and keep the cable " +
      "connected; the iPhone restarts at the end.", { what, date: fmtDate(s.date) }));
}

function backupJobText(job) {
  const pct = `${Math.floor(job.percent || 0)}%`;
  if (job.status === "running") {
    const phase = {
      start: t("Connecting…"), verify: t("Verifying…"),
      preparing: t("Preparing backup. Keep the iPhone unlocked and connected."),
      validating: t("Checking the completed backup…"),
      backup: t("Backing up the iPhone · {pct}", { pct }),
      snapshot: t("Saving the selected data…"), merge: t("Preparing the restore…"),
      restore: t("Restoring · {pct} · don't disconnect the iPhone", { pct }),
    }[job.phase] || "";
    const elapsed = Math.max(0, Math.floor(Date.now() / 1000 - (job.last_progress || job.started)));
    const waiting = elapsed >= 15 && ["preparing", "backup", "validating"].includes(job.phase)
      ? " · " + t("No new progress for {seconds}s", { seconds: elapsed }) : "";
    return (job.step || phase) + waiting + (job.hint ? "\n" + job.hint : "");
  }
  if (job.status === "done") return job.action === "restore" ? t("Done. The iPhone is restarting to finish.") : t("Backup complete.");
  if (job.status === "cancelled") return t("Cancelled");
  return job.error || t("Error");
}

function backupJobEnded(job) {
  if (job.ended) return;
  job.ended = true;
  loadBackups(true).then(() => {
    if (state.view === "backups") renderBackups();
    if (state.view === "apps") renderApps();
  });
}

$("#bk-full").onclick = () => startBackup([]);
$("#bk-restore-full").onclick = () => {
  const list = (state.backups?.full || []).filter((f) => f.complete);
  const r = list.find((f) => f.udid === state.udid) || list[0];
  if (r) restoreFull(r);
};
$("#bk-open").onclick = () => state.backups && api("/api/open-folder", { json: { path: state.backups.root } });
$("#bk-change").onclick = async () => {
  const { path } = await api("/api/pick/folder", { method: "POST" });
  if (!path) return;
  try { await api("/api/backups/folder", { json: { path } }); await openBackups(); } catch (e) { toast(e.message); }
};
$("#bk-encrypt").onchange = async (e) => {
  const enable = e.target.checked;
  e.target.checked = !enable;  // until the iPhone confirms
  const pw = enable
    ? await askPassword(t("Encrypt backups"), t("Choose a password for this iPhone's backups. Keep it safe: without it, " +
        "encrypted backups can't be restored. The iPhone may ask for its passcode."), t("Turn on"))
    : await askPassword(t("Turn off encryption"), t("Enter the current backup password. The iPhone may ask for its passcode."),
        t("Turn off"));
  if (pw === null) return;
  const udid = state.udid;
  e.target.disabled = true;
  let configured = false;
  try {
    state.backupInfo[udid] = await api(`/api/devices/${udid}/backup/encryption`, { json: { enable, password: pw } });
    configured = true;
    toast(enable ? t("Backup encryption turned on.") : t("Backup encryption turned off."), false);
  } catch (err) {
    toast(err.message);
    try { state.backupInfo[udid] = await api(`/api/devices/${udid}/backup/info`); } catch { delete state.backupInfo[udid]; }
  }
  renderBackups();
  if (configured && enable) await startBackup([], udid);
};

/* ---------------- local backup data viewer ---------------- */

const DV_KINDS = [["messages", "Messages"], ["contacts", "Contacts"], ["calls", "Call history"],
  ["notes", "Notes"], ["calendar", "Calendar"], ["safari", "Safari bookmarks"]];
let dvRecords = [], dvRequest = 0, dvEncrypted = false;

function dvCloseEditor() {
  const form = $("#dv-editor");
  form.hidden = true;
  form.replaceChildren();
}

function dvEdit(r) {
  const form = $("#dv-editor");
  dvCloseEditor();
  const fields = r.editable === "contact"
    ? [["first", "First name", r.first], ["middle", "Middle name", r.middle],
       ["last", "Last name", r.last], ["company", "Company", r.company]]
    : [["title", "Title", r.title], ["body", "Body", r.body]];
  if (r.editable === "contact")
    for (const m of r.methods || []) fields.push(["method:" + m.id, m.kind === "phone" ? "Phone" : "Email", m.value]);
  const inputs = {};
  for (const [key, label, value] of fields) {
    const row = document.createElement("label");
    row.textContent = t(label);
    const input = document.createElement(key === "body" ? "textarea" : "input");
    input.value = value || "";
    inputs[key] = input;
    row.appendChild(input);
    form.appendChild(row);
  }
  const save = document.createElement("button");
  save.className = "btn primary"; save.textContent = t("Save edited copy");
  const cancel = document.createElement("button");
  cancel.type = "button"; cancel.className = "btn ghost"; cancel.textContent = t("Cancel");
  cancel.onclick = dvCloseEditor;
  form.append(save, cancel);
  const source = $("#dv-source").value, kind = $("#dv-kind").value;
  const original = Object.fromEntries(Object.entries(inputs).map(([k, v]) => [k, v.value]));
  form.onsubmit = async e => {
    e.preventDefault();
    const edits = Object.fromEntries(Object.entries(inputs).filter(([k, v]) => v.value !== original[k])
      .map(([k, v]) => [k, v.value]));
    if (!Object.keys(edits).length) { dvCloseEditor(); return; }
    if (!await ask(t("Save edited copy"), t("The original backup will be kept. Restore the new copy separately."), t("Continue"))) return;
    save.disabled = true;
    try {
      const result = await api("/api/backups/edit-copy", { json: { source, kind, record_id: r.id, edits, confirmed: true } });
      await loadBackups(true);
      dvSources();
      $("#dv-source").value = "snapshot:" + result.id;
      $("#dv-status").textContent = t("Edited copy saved. Restore it from Backups when ready.");
    } catch (err) { $("#dv-status").textContent = err.message; }
    finally { save.disabled = false; }
  };
  form.hidden = false;
}

function dvSources() {
  dvCloseEditor();
  const kind = $("#dv-kind").value, select = $("#dv-source");
  select.replaceChildren();
  for (const f of state.backups?.full || []) {
    if (f.complete) select.add(new Option(`${f.name || f.udid} · ${fmtDate(f.date)}`, "full:" + f.udid));
  }
  for (const s of state.backups?.snapshots || []) {
    if (s.kind === (kind === "calls" ? "call_history" : kind))
      select.add(new Option(`${t("Selected backup")} · ${fmtDate(s.date)}`, "snapshot:" + s.id));
  }
  $("#dv-load").disabled = !select.options.length;
  dvRecords = [];
  dvRequest++;
  $("#dv-status").textContent = select.options.length ? "" : t("No backups yet.");
  dvRender();
}

function dvRender() {
  dvCloseEditor();
  const list = $("#dv-list"), detail = $("#dv-detail");
  list.replaceChildren();
  detail.textContent = "";
  const query = $("#dv-search").value.trim().toLocaleLowerCase();
  const sort = $("#dv-sort").value;
  const records = dvRecords.filter(r => JSON.stringify(r).toLocaleLowerCase().includes(query));
  records.sort((a, b) => sort === "date" ? (b.date || 0) - (a.date || 0)
    : String(a.title || "").localeCompare(String(b.title || "")));
  for (const r of records) {
    const button = document.createElement("button");
    button.className = "dv-item";
    button.textContent = [r.title || t("Untitled"), r.date ? fmtDate(r.date) : ""].filter(Boolean).join(" · ");
    button.onclick = () => {
      dvCloseEditor();
      const lines = [r.title || t("Untitled")];
      if (r.number) lines.push(r.number);
      if (r.duration != null) lines.push(t("Duration") + ": " + Math.round(r.duration) + " s");
      if (r.originated != null) lines.push(t("Direction") + ": " + t(r.originated ? "Outgoing" : "Incoming"));
      if (r.service) lines.push(t("Service") + ": " + r.service);
      if (r.answered != null) lines.push(t("Answered") + ": " + t(r.answered ? "Yes" : "No"));
      if (r.company) lines.push(r.company);
      if (r.phones?.length) lines.push(t("Phone") + ": " + r.phones.join(", "));
      if (r.emails?.length) lines.push(t("Email") + ": " + r.emails.join(", "));
      if (r.created) lines.push(t("Created") + ": " + fmtDate(r.created));
      if (r.date) lines.push(t("Date") + ": " + fmtDate(r.date));
      if (r.locked) lines.push(t("Locked note"));
      if (r.body) lines.push("", r.body);
      if (r.url) lines.push(r.url);
      if (r.end) lines.push(t("End date") + ": " + fmtDate(r.end));
      detail.textContent = lines.join("\n");
      if (r.editable && !dvEncrypted) {
        const edit = document.createElement("button");
        edit.type = "button"; edit.className = "btn"; edit.textContent = t("Edit");
        edit.onclick = () => dvEdit(r);
        detail.append(document.createElement("br"), edit);
      }
    };
    list.appendChild(button);
  }
}

$("#bk-view-data").onclick = async () => {
  await loadBackups(true);
  $("#dv-title").textContent = t("Data viewer");
  const kinds = $("#dv-kind"), sort = $("#dv-sort");
  kinds.replaceChildren(...DV_KINDS.map(([id, label]) => new Option(t(label), id)));
  sort.replaceChildren(new Option(t("Name"), "name"), new Option(t("Date"), "date"));
  $("#dv-search").value = "";
  dvSources();
  $("#dlg-data-viewer").showModal();
};
$("#dv-kind").onchange = dvSources;
$("#dv-source").onchange = () => {
  dvRequest++;
  dvRecords = [];
  $("#dv-status").textContent = "";
  dvRender();
};
$("#dv-search").oninput = dvRender;
$("#dv-sort").onchange = dvRender;
$("#dv-close").onclick = () => $("#dlg-data-viewer").close();
$("#dv-backup").onclick = () => {
  const kind = $("#dv-kind").value;
  $("#dlg-data-viewer").close();
  startBackup([kind === "calls" ? "call_history" : kind]);
};
$("#dlg-data-viewer").onclose = () => {
  dvCloseEditor();
  dvRequest++;
  dvRecords = [];
  $("#dv-list").replaceChildren();
  $("#dv-detail").textContent = "";
};
$("#dv-load").onclick = async () => {
  const source = $("#dv-source").value, kind = $("#dv-kind").value;
  if (!source) return;
  const info = source.startsWith("full:")
    ? state.backups.full.find(f => f.udid === source.slice(5))
    : state.backups.snapshots.find(s => s.id === source.slice(9));
  dvEncrypted = !!info?.encrypted;
  let password = "";
  if (info?.encrypted) {
    password = await askBackupPassword();
    if (password === null) return;
  }
  const request = ++dvRequest;
  $("#dv-status").textContent = t("Reading backup…");
  try {
    const result = await api("/api/backups/view-data", { json: { source, kind, password } });
    if (request !== dvRequest) return;
    dvRecords = result.records;
    $("#dv-status").textContent = result.missing ? t("This data is not present in the backup.")
      : t("{n} records", { n: dvRecords.length });
    dvRender();
  } catch (e) {
    if (request === dvRequest) {
      dvRecords = [];
      dvRender();
      $("#dv-status").textContent = e.message;
    }
  }
};

/* ---------------- files ---------------- */

Object.assign(state, {
  fsRoot: "media", fsPath: "/", fsMode: "browse", fsEntries: [], fsShown: [], fsSel: new Set(), fsLimit: 500,
  fsScan: null, fsLoadedFor: null,
  fsSort: loadPref("fs-sort", "name-asc"), fsGroup: loadPref("fs-group", "none"),
});
$("#fs-sort").value = state.fsSort;
$("#fs-group").value = state.fsGroup;

const TYPE_GROUPS = [
  [t("Images"), /^(jpe?g|heic|heif|png|gif|webp|tiff?|dng|bmp)$/],
  [t("Videos"), /^(mov|mp4|m4v|3gp|avi|mkv)$/],
  [t("Audio"), /^(mp3|m4a|aac|wav|caf|aiff?|flac|m4r)$/],
  [t("Documents"), /^(pdf|docx?|xlsx?|pptx?|pages|numbers|key|txt|rtf|csv|md|epub)$/],
  [t("Archives"), /^(zip|rar|7z|gz|tar|ipa|dmg)$/],
  [t("Databases"), /^(sqlite|db|sqlite-wal|sqlite-shm|realm)$/],
];
const typeGroup = (e) => e.dir ? t("Folders") : (TYPE_GROUPS.find(([, re]) => re.test(e.ext)) || [t("Other")])[0];
const fsTime = (e) => (e.mtime || e.btime) * 1000;
function fsGroupKey(e) {
  if (state.fsGroup === "none") return "";
  if (state.fsGroup === "type") return typeGroup(e);
  return e.dir && state.fsMode === "browse" ? "0-folders" : dateGroupKey(fsTime(e), state.fsGroup);
}
function fsGroupLabel(k) {
  if (state.fsGroup === "type") return k;
  return k === "0-folders" ? t("Folders") : dateGroupLabel(k, state.fsGroup);
}

async function openFiles() {
  await fillRoots();
  const key = `${state.udid}|${state.fsRoot}|${state.fsPath}|${state.fsMode}`;
  if (state.fsLoadedFor !== key) loadFiles();
  else renderFiles();
}

async function fillRoots() {
  const sel = $("#fs-root");
  let apps = state.appsFor === state.udid ? state.apps : null;
  if (!apps) {
    try { apps = (await api(`/api/devices/${state.udid}/apps`)).apps; } catch { apps = []; }
  }
  sel.innerHTML = `<option value="media"></option>`;
  sel.options[0].textContent = t("iPhone (media: DCIM, Downloads, Books…)");
  for (const a of apps.filter((x) => x.file_sharing)) {
    const o = document.createElement("option");
    o.value = `app:${a.bundle}`; o.textContent = t("App: {name}", { name: a.name });
    sel.appendChild(o);
  }
  if (![...sel.options].some((o) => o.value === state.fsRoot)) state.fsRoot = "media";
  sel.value = state.fsRoot;
}

async function loadFiles() {
  const key = `${state.udid}|${state.fsRoot}|${state.fsPath}|${state.fsMode}`;
  state.fsLoadedFor = key;
  state.fsSel.clear();
  state.fsEntries = [];
  state.fsLimit = 500;
  if (state.fsScan) { api(`/api/fs/scans/${state.fsScan}/cancel`, { method: "POST" }).catch(() => {}); state.fsScan = null; }
  renderCrumbs();
  renderFiles();
  const status = $("#fs-status");
  try {
    if (state.fsMode === "browse") {
      status.textContent = t("Reading the folder…");
      const list = await api(`/api/devices/${state.udid}/fs/list?root=${enc(state.fsRoot)}&path=${enc(state.fsPath)}`);
      if (state.fsLoadedFor !== key) return;
      state.fsEntries = list;
      status.textContent = "";
    } else {
      const scan = await api(`/api/devices/${state.udid}/fs/scan`, { json: { root: state.fsRoot, path: state.fsPath } });
      state.fsScan = scan.id;
      while (true) {
        const st = await api(`/api/fs/scans/${scan.id}`);
        if (state.fsLoadedFor !== key) return;
        if (st.status === "error") throw new Error(st.error);
        if (st.status !== "scanning") break;
        status.innerHTML = `<span></span> <button class="btn small ghost"></button>`;
        status.firstChild.textContent = t("Searching for files… {n} files in {dirs} folders", { n: st.done, dirs: st.dirs });
        status.lastChild.textContent = t("Stop");
        status.lastChild.onclick = () => api(`/api/fs/scans/${scan.id}/cancel`, { method: "POST" });
        await new Promise((r) => setTimeout(r, 800));
      }
      const done = await api(`/api/fs/scans/${scan.id}?items=true`);
      if (state.fsLoadedFor !== key) return;
      state.fsEntries = done.items;
      state.fsScan = null;
      status.textContent = done.status === "cancelled" ? t("Search stopped: showing what was found so far.") : "";
    }
  } catch (e) {
    state.fsLoadedFor = null;
    status.textContent = t("Error: {error}", { error: e.message });
  }
  renderFiles();
}

function renderCrumbs() {
  const c = $("#fs-crumbs");
  c.innerHTML = "";
  const parts = state.fsPath.split("/").filter(Boolean);
  const add = (label, path) => {
    const b = document.createElement("button");
    b.textContent = label;
    b.onclick = () => { state.fsPath = path; loadFiles(); };
    c.appendChild(b);
  };
  add($("#fs-root").selectedOptions[0]?.textContent.replace(/ \(.*/, "") || "iPhone", "/");
  parts.forEach((p, i) => { c.appendChild(document.createTextNode(" / ")); add(p, "/" + parts.slice(0, i + 1).join("/")); });
}

function renderFiles() {
  const q = $("#fs-search").value.trim().toLowerCase();
  const [field, dir] = state.fsSort.split("-");
  const sign = dir === "asc" ? 1 : -1;
  const keyOf = { name: (e) => e.name.toLowerCase(), size: (e) => e.size, date: fsTime, type: (e) => e.ext + " " + e.name.toLowerCase() }[field];
  let list = state.fsEntries.filter((e) => !q || e.name.toLowerCase().includes(q));
  list.sort((a, b) => {
    const ga = fsGroupKey(a), gb = fsGroupKey(b);
    if (ga !== gb) return state.fsGroup === "type" ? (ga < gb ? -1 : 1) : ga === "0-folders" ? -1 : gb === "0-folders" ? 1 : (ga < gb ? 1 : -1);
    if (state.fsGroup === "none" && a.dir !== b.dir) return a.dir ? -1 : 1;  // folders first
    const x = keyOf(a), y = keyOf(b);
    return (x < y ? -1 : x > y ? 1 : 0) * sign;
  });
  state.fsShown = list;
  const flat = state.fsMode === "flat";
  $("#fs-table").classList.toggle("flat", flat);
  const stats = new Map();
  for (const e of list) { const g = fsGroupKey(e), s = stats.get(g) || { n: 0, bytes: 0 }; s.n++; s.bytes += e.size; stats.set(g, s); }
  const tbody = $("#fs-table tbody");
  tbody.innerHTML = "";
  let lastGroup = null;
  for (const e of list.slice(0, state.fsLimit)) {
    const g = fsGroupKey(e);
    if (g && g !== lastGroup) {
      lastGroup = g;
      const s = stats.get(g);
      const tr = document.createElement("tr");
      tr.className = "grp";
      tr.innerHTML = `<td colspan="6"><b></b> <span class="muted"></span></td>`;
      tr.querySelector("b").textContent = fsGroupLabel(g);
      tr.querySelector("span").textContent = t("{n} items · {size}", { n: s.n, size: fmtBytes(s.bytes) });
      tbody.appendChild(tr);
    }
    const tr = document.createElement("tr");
    tr.className = e.dir ? "dir" : "";
    tr.innerHTML = `<td class="ck"><input type="checkbox"></td><td class="nm"><span class="fi"></span><a></a></td><td class="path-col muted small"></td>
      <td class="num"></td><td class="muted"></td><td class="muted"></td>`;
    const ck = tr.querySelector("input");
    ck.checked = state.fsSel.has(e.path);
    ck.onchange = () => { ck.checked ? state.fsSel.add(e.path) : state.fsSel.delete(e.path); updateFsSel(); };
    tr.querySelector(".fi").textContent = e.dir ? "📁" : "📄";
    const a = tr.querySelector("a");
    a.textContent = e.name;
    if (e.dir) {
      a.href = "#";
      a.onclick = (ev) => { ev.preventDefault(); state.fsPath = e.path; loadFiles(); };
    } else {
      a.href = fsFileUrl(e.path);
      a.target = "_blank";
      a.title = t("Open");
    }
    tr.children[2].textContent = posixDir(e.path);
    tr.children[3].textContent = e.dir ? "" : fmtBytes(e.size);
    tr.children[4].textContent = fsTime(e) ? new Date(fsTime(e)).toLocaleString(LOCALE) : "";
    tr.children[5].textContent = e.dir ? t("Folder") : (e.ext || "").toUpperCase();
    tbody.appendChild(tr);
  }
  $("#fs-more").hidden = list.length <= state.fsLimit;
  $("#fs-more").textContent = t("Show more ({n} left)", { n: list.length - state.fsLimit });
  if (!list.length && !$("#fs-status").textContent) $("#fs-status").textContent = state.fsEntries.length ? t("Nothing matches the filter.") : t("Empty folder.");
  updateFsSel();
}

const posixDir = (p) => p.slice(0, p.lastIndexOf("/")) || "/";
const fsFileUrl = (path, download = false) =>
  `/api/devices/${state.udid}/fs/file?root=${enc(state.fsRoot)}&path=${enc(path)}${download ? "&download=true" : ""}`;

function updateFsSel() {
  const sel = state.fsEntries.filter((e) => state.fsSel.has(e.path));
  const bytes = sel.reduce((s, e) => s + e.size, 0);
  $("#fs-selinfo").textContent = sel.length ? t("{n} selected · {size}", { n: sel.length, size: fmtBytes(bytes) }) : "";
  $("#fs-download").disabled = !sel.some((e) => !e.dir);
  $("#fs-delete").disabled = !sel.length;
  const shown = state.fsShown.slice(0, state.fsLimit);
  $("#fs-all").checked = shown.length > 0 && shown.every((e) => state.fsSel.has(e.path));
}

$("#fs-root").onchange = (e) => { state.fsRoot = e.target.value; state.fsPath = "/"; loadFiles(); };
$$("#fs-mode button").forEach((b) => (b.onclick = () => {
  $$("#fs-mode button").forEach((x) => x.classList.toggle("active", x === b));
  state.fsMode = b.dataset.m;
  if (state.fsMode === "flat" && state.fsSort.startsWith("name")) { state.fsSort = "size-desc"; $("#fs-sort").value = state.fsSort; }
  loadFiles();
}));
$("#fs-sort").onchange = (e) => { state.fsSort = e.target.value; savePref("fs-sort", state.fsSort); renderFiles(); };
$("#fs-group").onchange = (e) => { state.fsGroup = e.target.value; savePref("fs-group", state.fsGroup); renderFiles(); };
$("#fs-search").oninput = () => { state.fsLimit = 500; renderFiles(); };
$("#fs-more").onclick = () => { state.fsLimit += 1000; renderFiles(); };
$("#fs-refresh").onclick = () => loadFiles();
$("#fs-all").onchange = (e) => {
  state.fsShown.slice(0, state.fsLimit).forEach((x) => (e.target.checked ? state.fsSel.add(x.path) : state.fsSel.delete(x.path)));
  renderFiles();
};
$("#fs-download").onclick = () => {
  const sel = state.fsEntries.filter((e) => state.fsSel.has(e.path) && !e.dir);
  sel.forEach((e, i) => setTimeout(() => {
    const a = document.createElement("a");
    a.href = fsFileUrl(e.path, true); a.download = e.name;
    document.body.appendChild(a); a.click(); a.remove();
  }, i * 400));
};
$("#fs-delete").onclick = async () => {
  const sel = state.fsEntries.filter((e) => state.fsSel.has(e.path));
  const bytes = sel.reduce((s, e) => s + e.size, 0);
  const names = sel.slice(0, 8).map((e) => "• " + e.name + (e.dir ? " " + t("(folder and everything in it)") : "")).join("\n");
  if (!await ask(t("Delete {n} item(s) from the iPhone ({size})?", { n: sel.length, size: fmtBytes(bytes) }),
    `${t("This can't be undone.")}\n\n${names}${sel.length > 8 ? "\n…" : ""}`, t("Delete"), true)) return;
  try {
    const r = await api(`/api/devices/${state.udid}/fs/delete`, { json: { root: state.fsRoot, paths: sel.map((e) => e.path) } });
    const failed = new Set(r.failed);
    state.fsEntries = state.fsEntries.filter((e) => !state.fsSel.has(e.path) || failed.has(e.path));
    state.fsSel.clear();
    if (failed.size) toast(t("{n} item(s) couldn't be deleted.", { n: failed.size }));
    else toast(t("{n} item(s) deleted.", { n: sel.length }), false);
  } catch (e) { toast(e.message); }
  renderFiles();
};
$("#fs-mkdir").onclick = async () => {
  const dlg = $("#dlg-folder"), input = $("#folder-name");
  input.value = "";
  input.setCustomValidity("");
  input.oninput = () => input.setCustomValidity("");
  input.onkeydown = (e) => {
    if (e.key === "Enter") { e.preventDefault(); if (input.reportValidity()) dlg.close("ok"); }
  };
  dlg.returnValue = "";
  dlg.showModal();
  input.focus();
  const confirmed = await new Promise((resolve) => { dlg.onclose = () => resolve(dlg.returnValue === "ok"); });
  if (!confirmed) return;
  const name = input.value.trim();
  if (!name || name === "." || name === ".." || /[\\/]/.test(name)) {
    toast(t("Invalid folder name."));
    return;
  }
  try {
    await api(`/api/devices/${state.udid}/fs/mkdir`, { json: { root: state.fsRoot, path: `${state.fsPath.replace(/\/$/, "")}/${name}` } });
    await loadFiles();
  } catch (e) { toast(e.message); }
};
$("#fs-upload").onchange = async (e) => {
  const input = e.target;
  const list = [...input.files];
  input.value = "";
  if (!list.length) return;
  const folder = state.fsPath, root = state.fsRoot, udid = state.udid;
  let uploaded = 0;
  const errors = [];
  input.disabled = true;
  try {
    for (const [i, f] of list.entries()) {
      toast(t("Uploading {i}/{n}: {name} ({size})\u2026", { i: i + 1, n: list.length, name: f.name, size: fmtBytes(f.size) }), false);
      try {
        await api(`/api/devices/${udid}/fs/upload?root=${enc(root)}&path=${enc(folder)}&name=${enc(f.name)}`,
          { method: "POST", body: f, headers: { "Content-Type": "application/octet-stream" } });
        uploaded++;
      } catch (err) { errors.push(`${f.name}: ${err.message}`); }
    }
    if (errors.length) toast([uploaded ? t("{n} file(s) uploaded.", { n: uploaded }) : "", ...errors].filter(Boolean).join("\n"));
    else toast(t("{n} file(s) uploaded.", { n: uploaded }), false);
    if (state.udid === udid && state.fsRoot === root && state.fsPath === folder) await loadFiles();
  } finally { input.disabled = false; }
};

/* ---------------- screen (live mirroring: video + touch + keyboard) ---------------- */

const scr = { gen: 0, url: null, infoTimer: null, pressed: false, keys: new Set(), chain: Promise.resolve() };

async function openScreen() {
  const gen = ++scr.gen;  // also cancels a start from an earlier visit
  $("#sc-wrap").hidden = true;
  $("#sc-save").hidden = $("#sc-stop").hidden = $("#sc-control-wrap").hidden = true;
  $("#sc-fps").textContent = "";
  showScreenSetup(t("Checking the iPhone…"), false);
  let st;
  try { st = await api(`/api/devices/${state.udid}/screen/status`); }
  catch (e) { console.warn("screen status check failed", e); if (gen === scr.gen) showScreenSetup(t("Unable to check the iPhone screen status."), false); return; }
  if (gen !== scr.gen) return;
  if (st.connection !== "USB") return showScreenSetup(t("Connect the iPhone with the USB cable to see the screen."), false);
  if (st.developer_mode === false) {
    return showScreenSetup(t("Turn on <b>Developer Mode</b> on the iPhone: Settings › Privacy & Security › Developer Mode. " +
      "The iPhone restarts and asks for confirmation. Then come back here."), false, true);
  }
  if (st.error) { console.warn("screen connection failed", st.error); return showScreenSetup(t("Unable to connect to the iPhone. Check the USB cable and Developer Mode."), false); }
  if (!st.ready) {
    return showScreenSetup(t("To see the screen, the app needs to mount Apple's <b>developer image</b> on the iPhone " +
      "(a download of about 17 MB, personalized by Apple for this device). It changes nothing on the iPhone and " +
      "is removed by itself when it restarts."), !st.preparing, true);
  }
  showScreenSetup(t("Starting mirroring (a few seconds)…"), false);
  let r;
  try { r = await api(`/api/devices/${state.udid}/mirror/start`, { method: "POST" }); }
  catch (e) { console.warn("screen mirroring failed", e); if (gen === scr.gen) showScreenSetup(t("Unable to start screen mirroring. Reconnect the iPhone and try again."), false); return; }
  if (gen !== scr.gen || state.view !== "screen") return;
  scr.url = r.url;
  $("#sc-setup").hidden = true;
  $("#sc-wrap").hidden = false;
  $("#sc-save").hidden = $("#sc-stop").hidden = $("#sc-control-wrap").hidden = false;
  $("#sc-img").src = `${scr.url}/mjpeg?t=${Date.now()}`;
  updateControlCursor();
  clearInterval(scr.infoTimer);
  scr.infoTimer = setInterval(async () => {
    if (gen !== scr.gen) return;
    try {
      const info = await (await fetch(`${scr.url}/info`)).json();
      $("#sc-fps").textContent = info.streaming ? t("{n} fps", { n: info.fps.toFixed(0) }) : t("reconnecting…");
    } catch { $("#sc-fps").textContent = t("no connection"); }
  }, 2000);
}

function showScreenSetup(html, canPrepare, isHtml = false) {
  $("#sc-setup").hidden = false;
  const msg = $("#sc-msg");
  if (isHtml) msg.innerHTML = html; else msg.textContent = html;
  $("#sc-prepare").hidden = !canPrepare;
}

// Leaving the view drops the MJPEG connection; the server stops the mirror after ~90 s unwatched.
function stopScreen() {
  scr.gen++;
  clearInterval(scr.infoTimer);
  releaseAllKeys();
  $("#sc-img").removeAttribute("src");
}

$("#sc-prepare").onclick = async () => {
  $("#sc-prepare").hidden = true;
  $("#sc-msg").textContent = t("Downloading and mounting the developer image… (this can take 1 to 2 minutes)");
  try {
    await api(`/api/devices/${state.udid}/screen/prepare`, { method: "POST" });
    openScreen();
  } catch (e) {
    console.warn("screen preparation failed", e);
    showScreenSetup(t("Unable to prepare screen viewing. Reconnect the iPhone and try again."), true);
  }
};
$("#sc-stop").onclick = async () => {
  stopScreen();
  $("#sc-wrap").hidden = true;
  $("#sc-save").hidden = $("#sc-stop").hidden = $("#sc-control-wrap").hidden = true;
  $("#sc-fps").textContent = "";
  showScreenSetup(t("Mirroring stopped."), false);
  await api("/api/mirror/stop", { method: "POST" }).catch(() => {});
  const b = document.createElement("button");
  b.className = "btn primary"; b.textContent = t("View again"); b.onclick = openScreen;
  $("#sc-msg").append(" ", b);
};
$("#sc-save").onclick = () => window.open(`${scr.url}/frame.jpg?t=${Date.now()}`, "_blank");

/* input: everything goes to the mirror process, in order (a drag is contact… then release) */
const controlOn = () => $("#sc-control").checked && !$("#sc-wrap").hidden;
function updateControlCursor() { $("#sc-img").classList.toggle("control", $("#sc-control").checked); }
$("#sc-control").onchange = () => { updateControlCursor(); if (!controlOn()) releaseAllKeys(); };

function sendMirror(path, payload) {
  if (!scr.url) return scr.chain;
  const url = scr.url + path;
  // text/plain + no-cors: a "simple" request (no preflight); the mirror checks our Origin header
  scr.chain = scr.chain.then(() => fetch(url, {
    method: "POST", mode: "no-cors", headers: { "Content-Type": "text/plain" }, body: JSON.stringify(payload),
  }).catch(() => {}));
  return scr.chain;
}

function touchPoint(e) {
  const r = $("#sc-img").getBoundingClientRect();
  const clamp = (v) => Math.max(0, Math.min(65535, Math.round(v * 65535)));
  return { x: clamp((e.clientX - r.left) / r.width), y: clamp((e.clientY - r.top) / r.height) };
}
let lastMove = 0;
$("#sc-img").addEventListener("pointerdown", (e) => {
  if (!controlOn() || e.button !== 0) return;
  e.preventDefault();
  $("#sc-img").setPointerCapture(e.pointerId);
  scr.pressed = true;
  sendMirror("/touch", { type: "contact", ...touchPoint(e) });
});
$("#sc-img").addEventListener("pointermove", (e) => {
  if (!scr.pressed) return;
  const now = performance.now();
  if (now - lastMove < 16) return;  // ~60 samples/s is plenty for a swipe
  lastMove = now;
  sendMirror("/touch", { type: "contact", ...touchPoint(e) });
});
const endTouch = (e) => {
  if (!scr.pressed) return;
  scr.pressed = false;
  sendMirror("/touch", { type: "release", ...touchPoint(e) });
};
$("#sc-img").addEventListener("pointerup", endTouch);
$("#sc-img").addEventListener("pointercancel", endTouch);
$("#sc-img").addEventListener("contextmenu", (e) => { if (controlOn()) e.preventDefault(); });

$$("[data-hw]").forEach((b) => (b.onclick = () => sendMirror("/button", { name: b.dataset.hw })));

// KeyboardEvent.code (physical key) -> HID keyboard usage, as pymobiledevice3's viewer does
const CODE_TO_HID = (() => {
  const m = {};
  for (let i = 0; i < 26; i++) m["Key" + String.fromCharCode(65 + i)] = 0x04 + i;
  for (let i = 1; i <= 9; i++) m["Digit" + i] = 0x1D + i;
  m.Digit0 = 0x27;
  Object.assign(m, {
    Enter: 0x28, NumpadEnter: 0x28, Escape: 0x29, Backspace: 0x2A, Tab: 0x2B, Space: 0x2C,
    Minus: 0x2D, Equal: 0x2E, BracketLeft: 0x2F, BracketRight: 0x30, Backslash: 0x31, Semicolon: 0x33,
    Quote: 0x34, Backquote: 0x35, Comma: 0x36, Period: 0x37, Slash: 0x38, CapsLock: 0x39, Delete: 0x4C,
    ArrowRight: 0x4F, ArrowLeft: 0x50, ArrowDown: 0x51, ArrowUp: 0x52,
    ShiftLeft: 0xE1, ShiftRight: 0xE5, ControlLeft: 0xE0, ControlRight: 0xE4,
    AltLeft: 0xE2, AltRight: 0xE6, MetaLeft: 0xE3, MetaRight: 0xE7,
  });
  return m;
})();
let overScreen = false;
$("#sc-img").addEventListener("pointerenter", () => (overScreen = true));
$("#sc-img").addEventListener("pointerleave", () => (overScreen = false));
const typingInField = () => ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement?.tagName);

window.addEventListener("keydown", (e) => {
  if (state.view !== "screen" || !controlOn() || !overScreen || typingInField()) return;
  const u = CODE_TO_HID[e.code];
  if (u === undefined) return;
  e.preventDefault();
  if (!scr.keys.has(u)) { scr.keys.add(u); sendMirror("/key", { usages: [...scr.keys] }); }
});
window.addEventListener("keyup", (e) => {
  const u = CODE_TO_HID[e.code];
  if (u !== undefined && scr.keys.delete(u)) sendMirror("/key", { usages: [...scr.keys] });
});
window.addEventListener("blur", () => releaseAllKeys());
function releaseAllKeys() {
  if (scr.keys.size) { scr.keys.clear(); sendMirror("/key", { usages: [] }); }
}

// Text box -> key presses on a US layout (the iPhone sees an external US keyboard)
const SHIFTED = { "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0",
  "_": "-", "+": "=", "{": "[", "}": "]", "|": "\\", ":": ";", "\"": "'", "~": "`", "<": ",", ">": ".", "?": "/" };
const PLAIN = { "-": 0x2D, "=": 0x2E, "[": 0x2F, "]": 0x30, "\\": 0x31, ";": 0x33, "'": 0x34, "`": 0x35,
  ",": 0x36, ".": 0x37, "/": 0x38, " ": 0x2C, "\n": 0x28, "\t": 0x2B };
function charToUsage(ch) {
  if (/[a-z]/.test(ch)) return [ch.charCodeAt(0) - 97 + 0x04, false];
  if (/[A-Z]/.test(ch)) return [ch.charCodeAt(0) - 65 + 0x04, true];
  if (/[1-9]/.test(ch)) return [0x1D + Number(ch), false];
  if (ch === "0") return [0x27, false];
  if (PLAIN[ch] !== undefined) return [PLAIN[ch], false];
  if (SHIFTED[ch]) return [charToUsage(SHIFTED[ch])[0], true];
  return null;
}
$("#sc-send-text").onclick = async () => {
  const text = $("#sc-text").value;
  const skipped = new Set();
  for (const ch of text) {
    const k = charToUsage(ch);
    if (!k) { skipped.add(ch); continue; }
    const [u, shift] = k;
    sendMirror("/key", { usages: shift ? [0xE1, u] : [u] });
    sendMirror("/key", { usages: [] });
  }
  await scr.chain;
  if (skipped.size) toast(t("Characters not sent (the iPhone keyboard is US English): {chars}", { chars: [...skipped].join(" ") }));
};

/* ---------------- update ---------------- */

let firmwares = [];
async function openUpdate() {
  const d = current();
  $("#up-current").textContent = `iOS ${d.ios}`;
  $("#up-ptype").textContent = d.product_type;
  loadFirmwares();
  api("/api/ipsw/temp").then(r => { $("#up-temp-path").textContent = r.path; }).catch(() => {});
  pollUpdate();
}

$("#up-clean-temp").onclick = async () => {
  if (!await ask(t("Clear temporary files"),
      t("Delete firmware temporary files and incomplete downloads? Saved IPSW files will be kept."),
      t("Clear"), true)) return;
  try {
    const r = await api("/api/ipsw/cleanup", { method: "POST" });
    toast(t("Temporary files cleared ({size})", { size: fmtBytes(r.bytes) }), false);
  } catch (e) { toast(e.message || t("Could not clear temporary files")); }
};

async function loadFirmwares() {
  const list = $("#up-list");
  try {
    const r = await api(`/api/devices/${state.udid}/firmwares`);
    firmwares = r.firmwares;
  } catch (e) {
    console.warn("iOS version lookup failed", e);
    list.innerHTML = `<div class="muted">${t("Could not load signed iOS versions. Please try again later.")}</div>`;
    return;
  }
  list.innerHTML = firmwares.length ? "" : `<div class="muted">${t("No signed versions found.")}</div>`;
  for (const fw of firmwares) {
    const row = document.createElement("div");
    row.className = "fw";
    row.dataset.url = fw.url;
    row.innerHTML = `<span class="v"></span><span class="muted b"></span><span class="tag ok">${t("signed")}</span><span class="tag st"></span><span class="spacer"></span><span class="acts"></span><div class="bar" hidden><div></div></div>`;
    $(".v", row).textContent = fw.version;
    $(".b", row).textContent = `${fw.build} · ${fmtBytes(fw.size)}${fw.released ? " · " + new Date(fw.released).toLocaleDateString(LOCALE) : ""}`;
    const st = $(".st", row);
    if (fw.is_current) { st.textContent = t("current version"); }
    else if (!fw.can_update) { st.textContent = t("older (would require a restore)"); st.classList.add("bad"); }
    else st.remove();
    const acts = $(".acts", row);
    if (fw.can_update) {
      if (fw.downloaded) {
        const u = document.createElement("button");
        u.className = "btn primary small"; u.textContent = fw.is_current ? t("Reinstall") : t("Update");
        u.onclick = () => confirmUpdate(fw.local_path, fw.version);
        acts.appendChild(u);
      } else {
        const b = document.createElement("button");
        b.className = "btn small"; b.textContent = t("Download IPSW");
        b.onclick = async () => {
          try {
            const dest = await api("/api/ipsw/save-path", { json: { url: fw.url } });
            if (!dest.path) return;
            const job = await api("/api/ipsw/download", { json: { url: fw.url, path: dest.path, size: fw.size, sha1: fw.sha1 } });
            job.kind = "ipsw";
            state.jobs.set(job.id, job);
            renderTray(); renderFwProgress();
          } catch (e) { console.warn("iOS download failed", e); toast(t("Unable to download the iOS update. Please try again.")); }
        };
        acts.appendChild(b);
      }
    }
    list.appendChild(row);
  }
  renderFwProgress();
}

function renderFwProgress() {
  for (const job of state.jobs.values()) {
    if (job.kind !== "ipsw") continue;
    const row = $(`.fw[data-url="${CSS.escape(job.url)}"]`);
    if (!row) continue;
    const running = job.status === "running" || job.status === "verifying";
    const bar = $(".bar", row);
    bar.hidden = !running;
    $(".bar > div", row).style.width = `${job.bytes_total ? (job.bytes_done / job.bytes_total) * 100 : 0}%`;
    const btn = $(".acts button", row);
    if (btn && running) { btn.disabled = true; btn.textContent = job.status === "verifying" ? t("Verifying…") : `${Math.floor((job.bytes_done / (job.bytes_total || 1)) * 100)}%`; }
  }
}

$("#up-browse").onclick = async () => {
  const r = await api("/api/pick/ipsw", { method: "POST" });
  if (r.path) { $("#up-path").value = r.path; $("#up-check").click(); }
};
$("#up-check").onclick = async () => {
  const box = $("#up-inspect");
  const path = $("#up-path").value.trim().replace(/^"|"$/g, "");
  if (!path) return;
  box.innerHTML = `<div class="muted">${t("Verifying…")}</div>`;
  try {
    const r = await api(`/api/devices/${state.udid}/ipsw/inspect`, { json: { path } });
    const cur = current().ios;
    const newer = cmpVersion(r.version, cur) >= 0;
    const ok = r.compatible && r.signed !== false && newer;
    box.innerHTML = `<div class="fw"><span class="v"></span><span class="muted b"></span><span class="tag t1"></span><span class="tag t2"></span><span class="tag t3"></span><span class="spacer"></span><span class="acts"></span></div>`;
    $(".v", box).textContent = r.version;
    $(".b", box).textContent = `${r.build} · ${fmtBytes(r.size)}`;
    tag($(".t1", box), r.compatible, t("compatible"), t("not compatible with this device"));
    tag($(".t2", box), r.signed, t("signed by Apple"), r.signed === null ? t("signature not checked") : t("not signed"));
    tag($(".t3", box), newer, t("update"), t("older than the current one"));
    if (ok) {
      const u = document.createElement("button");
      u.className = "btn primary small"; u.textContent = t("Update");
      u.onclick = () => confirmUpdate(r.path, r.version);
      $(".acts", box).appendChild(u);
    }
  } catch (e) {
    console.warn("IPSW inspection failed", e);
    box.innerHTML = `<div class="tag bad"></div>`;
    box.firstChild.textContent = t("Unable to read this IPSW file. Check that it is a valid update file.");
  }
};
function tag(el, good, yes, no) { el.textContent = good ? yes : no; el.classList.add(good ? "ok" : "bad"); }
function cmpVersion(a, b) {
  const pa = a.split(".").map(Number), pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) { const d = (pa[i] || 0) - (pb[i] || 0); if (d) return d; }
  return 0;
}

let pendingUpdate = null;
function confirmUpdate(path, version) {
  if (current()?.connection !== "USB") { toast(t("Connect the iPhone with the USB cable to update.")); return; }
  pendingUpdate = path;
  $("#cu-version").textContent = version;
  $("#cu-path").textContent = path;
  $("#dlg-update").showModal();
  runPreflight(path);
}

async function runPreflight(path) {
  const list = $("#cu-checks"), go = $("#cu-go");
  go.disabled = true;
  $("#cu-recheck").hidden = true;
  list.innerHTML = `<li class="muted">${t("Checking the IPSW and the iPhone…")}</li>`;
  let r;
  try {
    r = await api(`/api/devices/${state.udid}/update/preflight`, { json: { path } });
  } catch (e) {
    console.warn("iOS update preflight failed", e);
    list.innerHTML = `<li class="bad"></li>`;
    list.firstChild.textContent = t("Unable to check the update requirements. Try again.");
    $("#cu-recheck").hidden = false;
    return;
  }
  if (pendingUpdate !== path) return;
  list.innerHTML = "";
  for (const c of r.checks) {
    const li = document.createElement("li");
    li.className = c.ok ? "ok" : "bad";
    li.innerHTML = `<span class="ic"></span><span class="t"></span><span class="d muted"></span>`;
    li.querySelector(".ic").textContent = c.ok ? "✓" : c.unknown ? "?" : "✗";
    li.querySelector(".t").textContent = c.label;
    li.querySelector(".d").textContent = c.detail || "";
    list.appendChild(li);
  }
  go.disabled = !r.ok;
  $("#cu-recheck").hidden = r.ok;
}
$("#cu-recheck").onclick = () => runPreflight(pendingUpdate);
$("#dlg-update").onclose = async () => {
  if ($("#dlg-update").returnValue !== "ok") return;
  try {
    state.updateLogLen = 0;
    $("#up-log").textContent = "";
    await api(`/api/devices/${state.udid}/update`, { json: { ipsw_path: pendingUpdate, confirm: true } });
    pollUpdate();
  } catch (e) { console.warn("iOS update start failed", e); toast(t("Unable to start the iOS update. Check the connection and try again.")); }
};
$("#up-cancel").onclick = async () => {
  if (!await ask(t("Stop the update?"), t("Stopping can leave the iPhone in recovery mode."), t("Stop update"), true)) return;
  await api("/api/update/cancel", { method: "POST" });
};

state.updating = false;
state.updateOp = null;
let updateTimer = null;
async function pollUpdate() {
  clearTimeout(updateTimer);
  let r;
  try { r = await api(`/api/update?since=${state.updateLogLen}`); } catch { r = { status: "idle" }; }
  if (r.status === "idle") { $("#up-run").hidden = true; return; }
  $("#up-run").hidden = false;
  const log = $("#up-log");
  if (r.log.length) {
    // the last line is a progress bar that keeps repainting: drop the stale copy before appending
    const lines = log.textContent ? log.textContent.split("\n") : [];
    if (lines.length && lines[lines.length - 1].startsWith("⟳ ") && r.log[0].startsWith("⟳ ")) lines.pop();
    log.textContent = lines.concat(r.log).join("\n");
    log.scrollTop = log.scrollHeight;
    state.updateLogLen = r.log_len - (r.log[r.log.length - 1].startsWith("⟳ ") ? 1 : 0);
  }
  // the iPhone reports its own progress: "'Progress': 10, 'Operation': 'RESTORE_IMAGE'"
  for (const line of r.log) {
    const m = PROGRESS_RE.exec(line);
    const s = m ? null : /Sending (\S+) \(\d+ bytes\)/.exec(line);
    if (m) state.updateOp = { pct: +m[1], op: m[2] };
    else if (s) state.updateOp = { pct: -1, op: "SENDING", what: s[1] };
  }
  const op = state.updateOp;
  const pct = r.status === "done" ? 100 : op && op.pct >= 0 ? op.pct : 0;
  $("#up-bar").style.width = `${pct}%`;
  $("#up-progress-text").textContent =
    r.status === "running" ? (op ? `${opLabel(op)}${op.pct >= 0 ? ` — ${op.pct}%` : "…"}` : t("Preparing…")) :
    r.status === "done" ? t("Update complete! The iPhone will finish setting up and restart.") :
    t("The update failed (code {code}). See the log below.", { code: r.exit_code ?? "?" });
  $("#up-cancel").hidden = r.status !== "running";
  const wasUpdating = state.updating;
  state.updating = r.status === "running";
  if (state.updating !== wasUpdating) showView();
  if (r.status === "running") updateTimer = setTimeout(pollUpdate, 1000);
}

const PROGRESS_RE = /'Progress': (-?\d+), 'Operation': '([A-Z_]+)'/;
const OP_LABELS = {
  SENDING: t("Sending to the iPhone"),
  RESTORE_IMAGE: t("Copying the new iOS to the iPhone"),
  VERIFY_RESTORE: t("Verifying the copied system"),
  FLASH_FIRMWARE: t("Writing firmware"),
  UPDATE_BASEBAND: t("Updating the modem"),
  REQUESTING_FUD_DATA: t("Sending component firmware"),
  CREATE_FILESYSTEM: t("Preparing the system volume"),
  RESIZING_MAIN_FS_PARTITION: t("Preparing storage"),
  WAIT_FOR_NAND: t("Preparing storage"),
  UPDATE_NAND_FIRMWARE: t("Preparing storage"),
  MOUNT_FILESYSTEMS: t("Mounting volumes"),
  UNMOUNT_FILESYSTEMS: t("Unmounting volumes"),
  CHECK_FILESYSTEMS: t("Checking volumes"),
  CHECK_LOGS: t("Checking"),
};
function opLabel(op) {
  if (op.op === "SENDING") return t("Sending to the iPhone");
  if (OP_LABELS[op.op]) return OP_LABELS[op.op];
  if (op.op.startsWith("UPDATE_")) return t("Updating the system component");
  return t("Updating iOS…");
}

/* ---------------- boot ---------------- */

$("#btn-refresh").onclick = () => refreshDevices(true);
api("/api/defaults").then((d) => { state.canDeletePhotos = d.can_delete_photos; }).catch(() => {});
api("/api/version").then((v) => {
  state.appVersion = v.version;
  const badge = $("#app-version");
  badge.textContent = `${t("Version")} ${v.version}`;
  $("#current-app-version").textContent = t("Current app version: {version}", { version: v.version });
  badge.onclick = openVersionDialog;
  badge.hidden = false;
}).catch(() => {});
function openVersionDialog() {
  $("#versions-ios").disabled = !state.udid || !!current()?.mode || !!current()?.error;
  $("#app-version-status").textContent = "";
  $("#versions-release").href = RELEASES_URL;
  $("#dlg-versions").showModal();
}
$("#app-update-entry").onclick = openVersionDialog;
function numericVersion(version) {
  const value = String(version || "").trim().replace(/^v/i, "").split(/[+-]/, 1)[0];
  if (!/^\d+(\.\d+)*$/.test(value)) return null;
  return value.split(".").map(Number);
}
function compareAppVersions(a, b) {
  // The first public release used 27.3.0 for iOS 27.3.
  const normalize = version => /^v?27\.3\.0$/i.test(String(version).trim()) ? "0.27.3" : version;
  const left = numericVersion(normalize(a)), right = numericVersion(normalize(b));
  if (!left || !right) return null;
  for (let i = 0; i < Math.max(left.length, right.length); i++) {
    const difference = (left[i] || 0) - (right[i] || 0);
    if (difference) return Math.sign(difference);
  }
  return 0;
}
$("#versions-check").onclick = async () => {
  const button = $("#versions-check");
  const status = $("#app-version-status");
  const release = $("#versions-release");
  button.disabled = true;
  status.textContent = t("Checking for updates…");
  release.href = RELEASES_URL;
  try {
    const response = await fetch(LATEST_RELEASE_API, {
      headers: { Accept: "application/vnd.github+json" }, cache: "no-store",
    });
    if (response.status === 404) {
      status.textContent = t("No app releases are available yet.");
      return;
    }
    if (!response.ok) throw new Error("release lookup failed");
    const latest = await response.json();
    const version = String(latest.tag_name || "").replace(/^v/i, "");
    const order = compareAppVersions(version, state.appVersion);
    if (!version || order == null) throw new Error("release version is invalid");
    status.textContent = order > 0
      ? t("A new version is available: {version}.", { version })
      : t("You already have the latest version ({version}).", { version: state.appVersion });
    release.href = latest.html_url || RELEASES_URL;
  } catch {
    status.textContent = t("Unable to check for updates. Open the Releases page to check manually.");
  } finally {
    button.disabled = false;
  }
};
$("#versions-ios").onclick = () => {
  $("#dlg-versions").close();
  showView("update");
};
let languageReload = false;
try {
  languageReload = sessionStorage.getItem("language-reload") === "1";
  sessionStorage.removeItem("language-reload");
} catch {}
refreshDevices(!languageReload);
pollUpdate();  // an update may already be running (e.g. after reloading the page)
setInterval(() => { if (!document.hidden) refreshDevices(false); }, 4000);
