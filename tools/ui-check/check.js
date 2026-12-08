// Compile every .slint file in ui/ and fail on errors. Same compiler as the
// Rust build (slint-build), shipped as a prebuilt binary in the npm package.
//   cd tools/ui-check && npm install && npm run check
const fs = require("fs");
const path = require("path");
const slint = require("slint-ui");

const uiDir = path.join(__dirname, "..", "..", "ui");
let failed = false;
for (const file of fs.readdirSync(uiDir).filter((f) => f.endsWith(".slint"))) {
  try {
    slint.loadFile(path.join(uiDir, file));
    console.log(`ok    ${file}`);
  } catch (e) {
    failed = true;
    console.log(`FAIL  ${file}\n${e.message}`);
    for (const d of e.diagnostics || []) {
      console.log(`  ${d.fileName}:${d.lineNumber}:${d.columnNumber} ${d.message}`);
    }
  }
}
process.exit(failed ? 1 : 0);
