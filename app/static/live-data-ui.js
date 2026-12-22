"use strict";

const LIVE_KINDS = [
  ["messages", "Messages", false], ["contacts", "Contacts", true],
  ["calls", "Call history", false], ["notes", "Notes", false],
  ["calendar", "Calendar", true], ["bookmarks", "Safari bookmarks", true],
];
const LIVE_LABELS = {
  firstname: "First name", middlename: "Middle name", lastname: "Last name",
  companyname: "Company", jobtitle: "Job title", organization: "Company",
  phone: "Phone", email: "Email", value: "Value", title: "Title", summary: "Title",
  url: "URL", startdate: "Start date", enddate: "End date", location: "Location",
  notes: "Notes", description: "Description", type: "Type", label: "Label",
  displayascompany: "Display as company", allday: "All day", name: "Name",
  calendar: "Calendar", folder: "Folder", parent: "Parent folder", duedate: "Due date",
};
let liveKind = "contacts", liveRecords = [], liveRequest = 0, livePending = Promise.resolve();
let liveSelected = null, liveSaving = false, liveLimit = 500;

function liveFieldLabel(key) {
  const name = String(key).split(".").at(-1);
  const normalized = name.toLowerCase().replace(/[^a-z0-9]/g, "");
  return t(LIVE_LABELS[normalized] || name);
}

function liveValue(value) {
  if (value == null) return "";
  if (typeof value === "boolean") return t(value ? "Yes" : "No");
  if (Array.isArray(value)) return value.map(liveValue).filter(Boolean).join("\n");
  if (typeof value === "object") return Object.entries(value)
    .map(([k, v]) => liveFieldLabel(k) + ": " + liveValue(v)).join("\n");
  if (typeof value === "string" && /^\d{4}-\d\d-\d\dT\d\d:/.test(value)) {
    const date = new Date(value);
    if (!Number.isNaN(date.getTime())) return date.toLocaleString(LOCALE);
  }
  return String(value);
}

function liveDetail(record) {
  liveSelected = record;
  const panel = $("#live-detail");
  panel.replaceChildren();
  if (!record) return;
  const heading = document.createElement("h2");
  heading.textContent = record.title || t("Untitled");
  panel.appendChild(heading);
  if (liveKind === "contacts" && record.editable) {
    const edit = document.createElement("button");
    edit.className = "btn";
    edit.textContent = t("Edit contact");
    edit.disabled = liveSaving;
    edit.onclick = () => liveEdit(record);
    panel.appendChild(edit);
  }
  const grid = document.createElement("dl");
  grid.className = "live-detail-grid";
  for (const item of record.details || []) {
    if (["contact", "contacts"].includes(item.label.toLowerCase())) continue;
    const value = liveValue(item.value);
    if (!value) continue;
    const term = document.createElement("dt"), desc = document.createElement("dd");
    term.textContent = liveFieldLabel(item.label) + (item.type ? " · " + t(String(item.type)) : "");
    desc.textContent = value;
    grid.append(term, desc);
  }
  panel.appendChild(grid);
}

function liveEdit(record) {
  if (liveSaving || !record.editable) return;
  const editingNote = liveKind === "notes";
  const panel = $("#live-detail"), form = document.createElement("form");
  form.className = "live-edit-form";
  const title = document.createElement("h2");
  title.textContent = t(editingNote ? "Edit note" : "Edit contact");
  form.appendChild(title);
  const inputs = new Map();
  for (const [key, value] of Object.entries(record.editable)) {
    const label = document.createElement("label");
    const input = document.createElement(editingNote && key === "content" ? "textarea" : "input");
    const info = record.edit_labels?.[key] || key;
    label.appendChild(document.createTextNode(editingNote ? t(key === "subject" ? "Title" : "Body") : typeof info === "string" ? liveFieldLabel(info)
      : liveFieldLabel(info.label) + (info.type ? " · " + t(String(info.type)) : "")));
    input.value = value;
    input.maxLength = editingNote ? 65536 : 1024;
    label.appendChild(input);
    form.appendChild(label);
    inputs.set(key, input);
  }
  const actions = document.createElement("div");
  actions.className = "live-edit-actions";
  const save = document.createElement("button"), cancel = document.createElement("button");
  save.className = "btn primary"; save.type = "submit"; save.textContent = t("Save");
  cancel.className = "btn"; cancel.type = "button"; cancel.textContent = t("Cancel");
  cancel.onclick = () => liveDetail(record);
  actions.append(save, cancel); form.appendChild(actions);
  const udid = state.udid;
  form.onsubmit = async (event) => {
    event.preventDefault();
    if (liveSaving || state.udid !== udid) return;
    const edits = Object.fromEntries([...inputs].filter(([k, el]) => el.value !== record.editable[k])
      .map(([k, el]) => [k, el.value]));
    if (!Object.keys(edits).length) { liveDetail(record); return; }
    if (!await ask(t(editingNote ? "Write note to iPhone?" : "Write contact to iPhone?"),
      t(editingNote ? "The selected note will be updated on the iPhone. Changes may also sync to its account." :
        "The selected contact will be updated on the iPhone. Changes may also sync to its account."),
      t("Save"))) return;
    if (state.udid !== udid) return;
    liveSaving = true;
    save.disabled = true; cancel.disabled = true;
    $("#live-refresh").disabled = true;
    for (const button of $("#live-tabs").querySelectorAll("button")) button.disabled = true;
    try {
      await api(`/api/devices/${enc(udid)}/live-${editingNote ? "notes" : "contacts"}/update`, {
        json: { record_id: record.id, revision: record.revision, edits, confirmed: true }
      });
      toast(t(editingNote ? "Note updated and verified." : "Contact updated and verified."), false);
    } catch (e) {
      toast(e.message);
    } finally {
      liveSaving = false;
      if (state.view === "live-data" && state.udid === udid) openLiveData();
    }
  };
  panel.replaceChildren(form);
}

function liveRender() {
  const list = $("#live-list");
  list.replaceChildren();
  liveDetail(null);
  const query = $("#live-search").value.trim().toLocaleLowerCase();
  const sort = $("#live-sort").value;
  const records = liveRecords.filter(r => JSON.stringify([r.title, r.subtitle, r.details]).toLocaleLowerCase().includes(query));
  records.sort((a, b) => sort === "date" ? String(b.subtitle || "").localeCompare(String(a.subtitle || ""))
    : (sort === "desc" ? -1 : 1) * String(a.title || "").localeCompare(String(b.title || ""), LOCALE));
  const fragment = document.createDocumentFragment();
  for (const record of records.slice(0, liveLimit)) {
    const button = document.createElement("button");
    button.className = "dv-item";
    const title = document.createElement("span");
    title.className = "live-record-title";
    title.textContent = record.title || t("Untitled");
    button.appendChild(title);
    if (record.subtitle) {
      const sub = document.createElement("span");
      sub.className = "live-subtitle"; sub.textContent = liveValue(record.subtitle);
      button.appendChild(sub);
    }
    button.onclick = () => {
      for (const el of list.querySelectorAll(".live-selected")) el.classList.remove("live-selected");
      button.classList.add("live-selected");
      liveDetail(record);
    };
    fragment.appendChild(button);
  }
  list.appendChild(fragment);
  if (records.length > liveLimit) {
    const more = document.createElement("button");
    more.className = "btn ghost"; more.textContent = t("Show more");
    more.onclick = () => { liveLimit += 500; liveRender(); };
    list.appendChild(more);
  }
}

async function openLiveData() {
  const tabs = $("#live-tabs");
  tabs.replaceChildren();
  for (const [kind, label, supported] of LIVE_KINDS) {
    const button = document.createElement("button");
    button.className = "btn" + (kind === liveKind ? " primary" : "");
    button.textContent = t(label);
    button.disabled = liveSaving || !supported;
    if (!supported) button.title = t("This category has no supported live device interface.");
    button.onclick = () => { liveKind = kind; $("#live-search").value = ""; openLiveData(); };
    tabs.appendChild(button);
  }
  const sort = $("#live-sort");
  sort.replaceChildren(new Option(t("Name (A–Z)"), "asc"), new Option(t("Name (Z–A)"), "desc"));
  if (liveKind === "calendar") sort.add(new Option(t("Date"), "date"));
  if (liveSaving) return;
  const request = ++liveRequest, udid = state.udid;
  const supported = LIVE_KINDS.find(([kind]) => kind === liveKind)?.[2];
  liveRecords = []; liveLimit = 500;
  liveRender();
  $("#live-refresh").disabled = !supported || !udid || liveSaving;
  if (!supported) {
    $("#live-status").textContent = t("This category has no supported live device interface.");
    return;
  }
  if (!udid) return;
  $("#live-status").textContent = t("Reading live iPhone data…");
  try {
    const kind = liveKind;
    livePending = livePending.catch(() => {}).then(() => {
      if (request !== liveRequest || state.view !== "live-data") return null;
      return api(`/api/devices/${enc(udid)}/live-data/${kind}`, { method: "POST" });
    });
    const data = await livePending;
    if (!data || request !== liveRequest || state.udid !== udid || state.view !== "live-data") return;
    liveRecords = data.records;
    $("#live-status").textContent = t("{n} records", { n: liveRecords.length });
    liveRender();
  } catch (e) {
    if (request === liveRequest && state.view === "live-data") $("#live-status").textContent = e.message;
  }
}

$("#live-refresh").onclick = () => openLiveData();
$("#live-search").oninput = () => { liveLimit = 500; liveRender(); };
$("#live-sort").onchange = liveRender;
