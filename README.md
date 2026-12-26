# Hover

![Windows: supported](https://img.shields.io/badge/Windows-supported-brightgreen)
![macOS: not supported yet](https://img.shields.io/badge/macOS-not_supported_yet-lightgrey)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

Select a word in any app, press a shortcut, and see its meaning in a small popup.

Hover uses a free online dictionary and needs no account or key. If you turn AI on
and add your own API key, it can also ask AI. It runs on Windows. macOS support and more AI models are planned.

## Run it

You need Rust 1.94.1 or later, Node.js, and on Windows the Visual Studio C++ tools.

```
npm install
npm run dev
```

`npm run build` makes an installer.

Hover starts in the tray, without a window. Select a word and press **Ctrl+Shift+D**. Esc, or a click
anywhere else, closes the popup. Settings and Quit are in the tray icon's menu.

## AI lookups (optional)

AI is off until you tick **Use AI lookups** in Settings and save an API key. Then you get two things:

- If the dictionary has no entry for a word, Hover asks AI.
- An **Ask AI** button appears in the popup.

If the dictionary can't be reached, Hover never asks AI by itself. It shows the button instead.

For now this works only with a Claude API key from the
[Claude Console](https://platform.claude.com/), and AI lookups are billed to your Console account.

## Good to know

- **What is sent:** each lookup sends the selected word or phrase (up to 5 words and 60 characters) to
  FreeDictionaryAPI.com. AI lookups send it to the Claude API.
- **Limits:** the dictionary allows 1,000 requests an hour from one internet address.
- **Your key** is stored only in Windows Credential Manager. The other settings are in
  `%APPDATA%\dev.hover.dictionary\settings.json`.
- **Your clipboard:** Hover copies the selection and then puts the clipboard back: text, pictures,
  files and most app formats. It can't put back metafile drawings, or live links to the app that
  the content came from. The copied word may show up in the clipboard history (Win+V).
- **Terminals:** Hover sends Ctrl+Insert instead of Ctrl+C to the common ones. A terminal inside
  an editor, such as VS Code, looks like the editor, so with nothing selected there, Ctrl+C reaches
  the running program and can stop it.
- **Administrator windows:** Hover can't read a word from a window that is running as administrator,
  because Windows blocks the copy key press. Copy the word yourself and look it up in a normal app, or
  run Hover as administrator, which is not recommended for everyday use.

## Develop

```
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
```

The tests use recorded dictionary replies, a mock AI client and a private clipboard. They need no key
and no internet connection.

## Credits

Dictionary entries come from [Wiktionary](https://en.wiktionary.org/), under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), through
[FreeDictionaryAPI.com](https://freedictionaryapi.com/). Hover shows a shortened version, and each
result links to its Wiktionary page. The recorded replies in `src-tauri/tests/data` come from there too.

## License

Hover's code is under the [MIT License](LICENSE). The dictionary text, including the recorded replies in
`src-tauri/tests/data`, stays under CC BY-SA 4.0.
