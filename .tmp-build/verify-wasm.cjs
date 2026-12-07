// Validate a stripped hosted-app wasm bundle: it must still compile, and the
// integrity attribute in ui/index.html must match the rewritten file.
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const ui = process.argv[2];
const index = fs.readFileSync(path.join(ui, "index.html"), "utf8");
let failures = 0;

for (const name of fs.readdirSync(ui).filter((n) => n.endsWith(".wasm"))) {
  const bytes = fs.readFileSync(path.join(ui, name));
  const valid = WebAssembly.validate(bytes);
  const digest = "sha384-" + crypto.createHash("sha384").update(bytes).digest("base64");
  const pattern = new RegExp('href="\\./' + name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + '"[^>]*?integrity="([^"]+)"');
  const m = index.match(pattern);
  const integrityOk = m ? m[1] === digest : null; // null = the page does not preload it
  if (!valid || integrityOk === false) failures++;
  console.log(
    `  ${name}: ${(bytes.length / 1e6).toFixed(1)}MB validate=${valid} integrity=${integrityOk === null ? "not-referenced" : integrityOk}`
  );
}
process.exit(failures ? 1 : 0);