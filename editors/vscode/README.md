# PG for Visual Studio Code

- Highlighting for `.pg` files, including string interpolation and contracts.
- The PG language server (`pg lsp`): errors as you type, completion, hover with types
  and docs, go to definition, references, rename, inlay hints and quick fixes.
- Commands: **PG: Run File**, **PG: Test File**, **PG: Verify Contracts**,
  **PG: Profile File** (`pg run --profile`) and **PG: Debug File**.
- Breakpoints in `.pg` files. **PG: Debug File** builds a debug executable and starts
  [CodeLLDB](https://marketplace.visualstudio.com/items?itemName=vadimcn.vscode-lldb)
  or the [C/C++ extension](https://marketplace.visualstudio.com/items?itemName=ms-vscode.cpptools)
  on it. Variables keep their PG names (`total_3`), strings show as text, arrays show
  their length, and stepping skips the runtime's own functions.

## Settings

| Setting | Default | |
|---|---|---|
| `pg.path` | `pg` | the pg executable |
| `pg.debugger` | `auto` | `lldb` (CodeLLDB), `cppdbg` (C/C++ extension) or `auto` |

## Building the extension

```sh
cd editors/vscode
npm install
npx vsce package        # pg-lang-0.6.0.vsix
code --install-extension pg-lang-0.6.0.vsix
```
