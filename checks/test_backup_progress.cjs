const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const source = fs.readFileSync("app/static/app.js", "utf8");
const start = source.slice(source.indexOf("async function startBackup("), source.indexOf("async function startRestore("));
const handlerStart = source.indexOf('$("#bk-encrypt").onchange =');
const handler = source.slice(handlerStart, source.indexOf("/* ---------------- local backup data viewer", handlerStart));
const elements = { "#bk-encrypt": {} };
const calls = [];
const context = vm.createContext({
  $: (key) => elements[key],
  state: { udid: "phone", backupInfo: {}, backups: { full: [] }, jobs: new Map(), view: "backups" },
  askPassword: async () => "secret",
  askBackupPassword: async () => "secret",
  t: (s) => s,
  toast: () => {},
  renderTray: () => {},
  renderBackups: () => {},
  api: async (url) => {
    calls.push(url);
    if (url.endsWith("/encryption")) return { will_encrypt: true };
    if (url.endsWith("/backup")) return { id: "job", kind: "backup", udid: "phone" };
    throw new Error("Unexpected request");
  },
});
vm.runInContext(start + handler, context);
(async () => {
  await elements["#bk-encrypt"].onchange({ target: { checked: true } });
  assert.deepEqual(calls, ["/api/devices/phone/backup/encryption", "/api/devices/phone/backup"]);
  assert.equal(context.state.jobs.size, 1);
  console.log("Encryption setup starts a backup.");
})().catch((error) => { console.error(error); process.exitCode = 1; });
