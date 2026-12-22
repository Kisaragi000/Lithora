<p align="center">
  <img src="public/Lithora-logo.svg" alt="Lithora logo" width="96">
</p>

<h1 align="center">Lithora</h1>

<p align="center">
  <strong>A free and open source word processor for Windows and Linux.</strong><br>
  Open, edit and save Word (.docx, .doc), RTF, OpenDocument (.odt), HTML, Markdown and text files,<br>
  edit and sign PDFs, and write in English, Russian and Armenian.
</p>

<p align="center">
  <a href="https://github.com/Kisaragi000/Lithora/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Kisaragi000/Lithora?color=376FA3&label=download"></a>
  <img alt="Windows and Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-6C9FCB">
  <a href="#license"><img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-083B69"></a>
</p>

<p align="center">
  <img src="docs/screenshots/lithora-editor.png" alt="Lithora editing a document with English, Russian and Armenian text" width="860">
</p>

Lithora is free to download, free to use and free to share. There are no accounts, no
subscriptions, no ads and no cloud: your documents stay on your computer. The full source code
is here on GitHub under the MIT and Apache-2.0 licenses.

> Lithora is young. It handles everyday documents well, but complex Word layouts may not look
> exactly the same yet. If a document comes out wrong, please
> [open an issue](https://github.com/Kisaragi000/Lithora/issues).

## Download

Get the latest version from the **[Releases page](https://github.com/Kisaragi000/Lithora/releases/latest)**.

| System | File |
|---|---|
| Windows 10 and 11 | `Lithora_<version>_x64-setup.exe` |
| Ubuntu, Debian, Mint | `Lithora_<version>_amd64.deb` |
| Fedora, openSUSE | `Lithora-<version>-1.x86_64.rpm` |
| Any Linux | `Lithora_<version>_amd64.AppImage` (make it executable, then run it) |

Lithora installs on its own: you don't need Microsoft Office, LibreOffice or anything else.
The Windows installer doesn't need administrator rights. Because the installer is not
code-signed yet, Windows SmartScreen may say the publisher is unknown; choose
**More info**, then **Run anyway**.

Lithora updates itself: click **Check for updates** in the title bar, and the new version
installs and restarts the app. See what changed in each version in [CHANGELOG.md](CHANGELOG.md).

## Features

**Documents**
- Opens Word files (.docx, .docm, .dotx, .doc), RTF, OpenDocument (.odt), HTML, Markdown and
  plain text.
- Saves Word (.docx and .doc), RTF, OpenDocument, HTML, Markdown and text, and exports PDF.
- Keeps page layout, tables, columns, headers and footers as close to Word as it can.
- Armenian and Cyrillic text survives the trip through RTF and Word unchanged.

**PDF**
- Open a PDF and edit its text in place: the PDF's own font, size and colour are kept, and
  the rest of the page stays exactly as it was.
- Move, resize or delete pictures and shapes, add new text, and sign.
- A Fonts panel, like the Missing Fonts dialogs of InDesign and Photoshop, lists every font
  the PDF uses. A missing font can be found (pick its font file) or replaced with an
  installed one.
- Save As keeps the original file and adds the changes, so everything else in the PDF
  (bookmarks, forms, links) is left alone.

**Writing**
- A Word-style ribbon (File, Home, Insert, Design, Layout, References, Review and View), with
  Table and Header & Footer tabs that appear when you need them.
- Several documents open at once, in tabs; drag a tab out to give it its own window.
- Font, Paragraph and Page setup dialogs, styles, columns, page borders and watermarks.
- Tables that edit like a spreadsheet: click anywhere in a cell, drag borders to resize (they
  stick to equal widths and to other tables), and click + at the edge to add a row or column.
- Select several things at once: draw a box around pictures and shapes or Ctrl+click them, then
  move, line up, group or copy them together. Ctrl+drag selects separate pieces of text.
- Snapping guides: pictures, shapes, text boxes and tables line up with the margins and with
  each other as you drag them.
- Pictures, shapes, text boxes, equations, symbols, links and bookmarks.
- Table of contents, footnotes and endnotes, captions and cross-references.
- Find and replace, change case (Shift+F3), comments, tracked changes and document compare.
- Spell check as you type in English, Russian and Armenian, with suggestions on right-click.
- Proofread panel with grammar and style checks for English, and basic checks for Russian and
  Armenian. Everything runs offline.

**Signing, printing and protecting**
- Draw your signature with a mouse, pen or finger, save it, and place it anywhere in a
  document. A drawn signature is a picture, not a certified digital signature, so check what
  the person or office you send the document to accepts.
- Print to any installed printer, with copies, page ranges and two-sided printing, and see
  the pages first in print preview.
- Open and save password-protected Word files.

**Peace of mind**
- A History panel: click any earlier step to go back to it.
- AutoRecover keeps a copy of unsaved work and brings it back after a crash.
- A Recent files list, and the window remembers its size and place.

**Languages**
- Light and dark mode, or whichever your computer uses, with dark pages if you want them.
- The interface is available in English, Russian (Русский) and Armenian (Հայերեն).

<p align="center">
  <img src="docs/screenshots/lithora-table.png" alt="A Word document with a table, with the Lithora interface in Russian" width="860">
</p>

## Build from source

You need [Node.js](https://nodejs.org) 20 or newer, [Rust](https://rustup.rs), and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
git clone https://github.com/Kisaragi000/Lithora.git
cd Lithora
npm install

npm run tauri dev     # run Lithora from source
npm run tauri build   # build installers (in src-tauri/target/release/bundle)
npm run lint          # type check
```

To build the Windows installer on Linux, install `nsis` and `mingw-w64`, run
`rustup target add x86_64-pc-windows-gnu`, then
`npm run tauri build -- --target x86_64-pc-windows-gnu --bundles nsis`.

### How it is built

Lithora is a [Tauri](https://tauri.app) app: the interface is React and TypeScript, and the
document engine is Rust. The engine is based on the open source crates of
[WordCraft](https://github.com/storytold/wordcraft), which read and write the file formats,
lay out pages and export PDF. Lithora adds its own interface, Armenian and Russian support,
signatures, printing and more on top.

| Path | What it holds |
|---|---|
| `src/desktop/` | The interface: ribbon, page view, dialogs, panels, translations |
| `src-tauri/src/` | The desktop shell: engine bridge, printing, proofreading, signatures, updates |
| `src-tauri/vendor/` | Lithora's patched copies of three WordCraft crates (file formats, proofing, layout) |
| `src-tauri/dictionaries/` | Russian and Armenian spelling dictionaries |
| `third-party/` | Licenses and notices of bundled third-party code and fonts |

### Releases

Raise the version number in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml` and
`src-tauri/Cargo.lock` (the installers take theirs from `package.json`, and a test checks that
they agree), add a section for it at the top of [CHANGELOG.md](CHANGELOG.md), then merge to `main`. GitHub Actions builds the Windows and Linux
installers and publishes the release with that section as its notes, and the app's update
button picks it up. Merges that keep the version number don't publish anything.

## Contributing

Bug reports, document samples that don't open correctly, translations and pull requests are
all welcome. Please open an [issue](https://github.com/Kisaragi000/Lithora/issues) to start.

## Privacy

Lithora has no accounts, no ads, no analytics and no tracking. Your documents stay on your
computer. The only time Lithora goes online is to ask GitHub whether a newer version exists
(you can turn this off in **Settings**) and to download an update when you choose to install
it. See [PRIVACY.md](PRIVACY.md).

## License

Lithora is free and open source software, licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Unless you say otherwise, any contribution you submit for inclusion in
Lithora is dual licensed in the same way, without any additional terms or conditions.

## No warranty

Lithora is provided "as is", without warranty of any kind, and its authors are not liable for
any damages arising from its use. The full terms are in [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). Keep backup copies of important documents, and check
documents converted from other formats before relying on them.

## Trademarks

Microsoft, Word and Windows are trademarks of the Microsoft group of companies. Lithora is an
independent project and is not affiliated with, sponsored by or endorsed by Microsoft. Names of
other products are used only to describe the file formats Lithora opens and saves.

## Credits

Lithora's document engine is built on [WordCraft](https://github.com/storytold/wordcraft)
(MIT OR Apache-2.0), and printing on its craft-print crate. English grammar checking uses [Harper](https://github.com/Automattic/harper)
(Apache-2.0). PDFs are read and written with [lopdf](https://github.com/J-F-Liu/lopdf) (MIT) and drawn
with [hayro](https://github.com/LaurenzV/hayro) (Apache-2.0 OR MIT). The Russian and Armenian dictionaries, the fonts and the other bundled code
are listed with their licenses in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
