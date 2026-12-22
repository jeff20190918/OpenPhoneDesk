const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const context = vm.createContext({ I18N: {} });
for (const file of ["zh-TW.js", "zh-TW.app.js", "pt.js", "pt.app.js",
  "locales.generated.js", "backup-status.js", "device-data.js"]) {
  vm.runInContext(fs.readFileSync("app/static/lang/" + file, "utf8"), context);
}
const keys = ["Save", "Edit contact", "Write contact to iPhone?",
  "The selected contact will be updated on the iPhone. Changes may also sync to its account.",
  "Contact updated and verified.", "Invalid contact field.",
  "The contact changed on the iPhone. Refresh before editing.",
  "Contact write could not be verified. Refresh and check the iPhone before retrying."];
for (const lang of ["zh-TW", "zh-CN", "ja", "ko", "ru", "es", "fr", "de", "it", "pt"]) {
  for (const key of keys) {
    assert.ok(context.I18N[lang]?.[key], lang + ": " + key);
    assert.notEqual(context.I18N[lang][key], key, lang + ": " + key);
  }
}
