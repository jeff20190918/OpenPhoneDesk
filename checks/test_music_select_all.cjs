const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const source = fs.readFileSync("app/static/app.js", "utf8");
const selection = source.slice(source.indexOf("function renderMusicSelection()"), source.indexOf("async function openMusic("));
const elements = new Map();
const element = (selector) => {
  if (!elements.has(selector)) elements.set(selector, { setAttribute(name, value) { this[name] = value; } });
  return elements.get(selector);
};
const rows = ["a", "b", "c"].map((id) => ({
  dataset: { trackId: id }, classList: { toggle() {} }, setAttribute() {},
  check: {}, querySelector() { return this.check; },
}));
const state = { music: { tracks: ["a", "b", "c"].map((id) => ({ id })) }, musicSelected: new Set(["a"]) };
const context = { state, $: element, $$: () => rows, t: (s) => s, Set, String };
vm.runInNewContext(selection, context);
const all = element("#mu-select-all");
context.renderMusicSelection();
assert.equal(all.indeterminate, true);
all.onchange({ target: { checked: true } });
assert.equal(state.musicSelected.size, 3);
assert.equal(all.checked, true);
assert.ok(rows.every((row) => row.check.checked));
all.onchange({ target: { checked: false } });
assert.equal(state.musicSelected.size, 0);
assert.equal(all.indeterminate, false);
state.music = { tracks: [] };
context.renderMusicSelection();
assert.equal(all.disabled, true);
