// PG for VS Code: starts `pg lsp` and adds commands to run, test, debug and profile.
"use strict";
const vscode = require("vscode");
const path = require("path");
const fs = require("fs");
const os = require("os");
const { execFile } = require("child_process");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

function pgPath() {
  return vscode.workspace.getConfiguration("pg").get("path") || "pg";
}

function startClient(context) {
  client = new LanguageClient(
    "pg",
    "PG language server",
    { command: pgPath(), args: ["lsp"] },
    { documentSelector: [{ scheme: "file", language: "pg" }] }
  );
  context.subscriptions.push(client);
  return client.start();
}

/** The .pg file of the active editor, saved; undefined (with a message) otherwise. */
async function currentFile() {
  const ed = vscode.window.activeTextEditor;
  if (!ed || ed.document.languageId !== "pg") {
    vscode.window.showErrorMessage("Open a .pg file first.");
    return undefined;
  }
  if (ed.document.isDirty) await ed.document.save();
  return ed.document.uri.fsPath;
}

let terminal;
function runInTerminal(args, file) {
  if (!terminal || terminal.exitStatus !== undefined) {
    terminal = vscode.window.createTerminal("PG");
  }
  terminal.show(true);
  const quote = (s) => (/^[\w./:\\-]+$/.test(s) ? s : JSON.stringify(s));
  const cwd = path.dirname(file);
  terminal.sendText(`cd ${quote(cwd)} && ${[pgPath(), ...args].map(quote).join(" ")}`);
}

function hasExtension(id) {
  return vscode.extensions.getExtension(id) !== undefined;
}

/** Builds a debug executable (the #line markers point at absolute .pg paths) and
 *  starts CodeLLDB or the C/C++ extension on it, stopped at nothing: breakpoints set
 *  in .pg files apply. */
async function debugFile() {
  const file = await currentFile();
  if (!file) return;
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pg-debug-"));
  const exe = path.join(dir, path.basename(file, ".pg") + (process.platform === "win32" ? ".exe" : ""));
  const built = await new Promise((resolve) => {
    execFile(pgPath(), ["build", file, "-o", exe], { cwd: path.dirname(file), env: { ...process.env, PG_NO_TCC: "1" } },
      (err, _out, stderr) => resolve(err ? stderr || String(err) : null));
  });
  if (built !== null) {
    vscode.window.showErrorMessage("pg build failed: " + built.split("\n")[0]);
    return;
  }
  let kind = vscode.workspace.getConfiguration("pg").get("debugger") || "auto";
  if (kind === "auto") {
    kind = hasExtension("vadimcn.vscode-lldb") ? "lldb" : hasExtension("ms-vscode.cpptools") ? "cppdbg" : "";
  }
  const common = { name: "PG: " + path.basename(file), request: "launch", program: exe, cwd: path.dirname(file), args: [] };
  let config;
  if (kind === "lldb") {
    config = {
      ...common,
      type: "lldb",
      initCommands: [
        "settings set target.process.thread.step-avoid-regexp ^(pg_[^_]+(_[^_]+)*|mk_.*)$",
        'type summary add --summary-string "${var.data%s}" PgStr',
        'type summary add --summary-string "[${var.len} element(s)]" PgArr',
      ],
    };
  } else if (kind === "cppdbg") {
    config = {
      ...common,
      type: "cppdbg",
      MIMode: process.platform === "darwin" ? "lldb" : "gdb",
      setupCommands: [{ text: "skip -rfunction ^(pg_[^_]+(_[^_]+)*|mk_.*)$", ignoreFailures: true }],
    };
  } else {
    vscode.window.showErrorMessage(
      "Debugging PG needs CodeLLDB (vadimcn.vscode-lldb) or the C/C++ extension (ms-vscode.cpptools). Or run `pg debug` in a terminal."
    );
    return;
  }
  await vscode.debug.startDebugging(vscode.workspace.getWorkspaceFolder(vscode.Uri.file(file)), config);
}

function activate(context) {
  const cmd = (name, fn) => context.subscriptions.push(vscode.commands.registerCommand(name, fn));
  cmd("pg.run", async () => {
    const f = await currentFile();
    if (f) runInTerminal(["run", f], f);
  });
  cmd("pg.test", async () => {
    const f = await currentFile();
    if (f) runInTerminal(["test", f], f);
  });
  cmd("pg.verify", async () => {
    const f = await currentFile();
    if (f) runInTerminal(["verify", f], f);
  });
  cmd("pg.profile", async () => {
    const f = await currentFile();
    if (f) runInTerminal(["run", "--profile", f], f);
  });
  cmd("pg.debug", debugFile);
  cmd("pg.restartServer", async () => {
    if (client) await client.stop();
    await startClient(context);
  });
  startClient(context).catch((e) =>
    vscode.window.showWarningMessage(`PG language server not started (${e}). Set "pg.path" to the pg executable.`)
  );
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
