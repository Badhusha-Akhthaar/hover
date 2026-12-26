# Hover

Select a word in any app, press a shortcut, and see its meaning in a small popup.

Hover looks words up with AI, using your own API key. It runs on Windows. macOS support, more AI
models and a dictionary for people without a key are planned.

## Run it

You need Rust 1.94.1 or later, Node.js, and on Windows the Visual Studio C++ tools.

```
npm install
npm run dev
```

`npm run build` makes an installer.

On first start, Hover opens its settings, where you paste your API key. For now it works only with
a Claude API key from the [Claude Console](https://platform.claude.com/), and lookups are billed to
your Console account.

Then select a word and press **Ctrl+Shift+D**. Esc, or a click anywhere else, closes the popup.
Settings and Quit are in the tray icon's menu.

## Good to know

- **Your key** is stored only in Windows Credential Manager. The model and the shortcut are in
  `%APPDATA%\dev.hover.dictionary\settings.json`.
- **What is sent:** the selected word or phrase (up to 5 words and 60 characters), to the Claude API.
- **Your clipboard:** Hover copies the selection and then puts the clipboard back: text, pictures,
  files and most app formats. It can't put back metafile drawings, or live links to the app that
  the content came from. The copied word may show up in the clipboard history (Win+V).
- **Terminals:** Hover sends Ctrl+Insert instead of Ctrl+C to the common ones. A terminal inside
  an editor, such as VS Code, looks like the editor, so with nothing selected there, Ctrl+C reaches
  the running program and can stop it.
- **Apps run as administrator** ignore the copy, unless Hover is run as administrator too.

## Develop

```
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
```

The tests use a mock AI client and a private clipboard. They need no key.
