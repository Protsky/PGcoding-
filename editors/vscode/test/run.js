// Runs test/suite.js inside a downloaded VS Code with this extension loaded:
//   npm test   (needs `pg` on PATH; on Linux without a display, use xvfb-run)
const path = require("path");
const { runTests } = require("@vscode/test-electron");

runTests({
  extensionDevelopmentPath: path.resolve(__dirname, ".."),
  extensionTestsPath: path.resolve(__dirname, "suite.js"),
  launchArgs: [path.resolve(__dirname, "fixture"), "--disable-extensions", "--disable-gpu", "--no-sandbox"],
}).catch((e) => {
  console.error(e);
  process.exit(1);
});
