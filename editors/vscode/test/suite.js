// Inside VS Code: the extension highlights .pg files, starts `pg lsp` and gets its
// diagnostics and hovers.
const assert = require("assert");
const path = require("path");
const vscode = require("vscode");

async function until(what, f, ms = 30000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v) return v;
    if (Date.now() > end) throw new Error("timed out waiting for " + what);
    await new Promise((r) => setTimeout(r, 200));
  }
}

exports.run = async function () {
  const uri = vscode.Uri.file(path.resolve(__dirname, "fixture", "broken.pg"));
  const doc = await vscode.workspace.openTextDocument(uri);
  await vscode.window.showTextDocument(doc);
  assert.strictEqual(doc.languageId, "pg");

  const diags = await until("diagnostics", () => {
    const d = vscode.languages.getDiagnostics(uri);
    return d.length ? d : null;
  });
  console.log("diagnostics:", diags.map((d) => `${d.range.start.line + 1}: ${d.message}`).join(" | "));
  assert.ok(diags.some((d) => d.range.start.line === 5), "an error on line 6");

  const ok = vscode.Uri.file(path.resolve(__dirname, "fixture", "ok.pg"));
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(ok));
  const hovers = await until("hover", async () => {
    const h = await vscode.commands.executeCommand("vscode.executeHoverProvider", ok, new vscode.Position(5, 13));
    return h && h.length ? h : null;
  });
  const text = hovers.map((h) => h.contents.map((c) => c.value || c).join("\n")).join("\n");
  console.log("hover:", text.replace(/\n/g, " "));
  assert.ok(text.includes("Int"), "hover shows the type of twice");

  const cmds = await vscode.commands.getCommands(true);
  for (const c of ["pg.run", "pg.test", "pg.debug", "pg.profile", "pg.verify"]) assert.ok(cmds.includes(c), c);
  console.log("PG extension test passed");
};
