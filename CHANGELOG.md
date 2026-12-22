# What's new in Lithora

Each version's notes also appear on its [release page](https://github.com/Kisaragi000/Lithora/releases)
and in Lithora's update prompt.

## 0.8.0

**Dark mode**
- The sun or moon at the top of the window switches between light and dark.
- Settings > Appearance: Light, Dark, or Auto, which follows your computer. It covers the
  ribbon, menus, panels, dialogs and PDF tools, and changes at once in every Lithora window.
- Pages stay white, as they will print. "Dark pages too" shows documents and PDFs as light text
  on dark. That is only on the screen: files and prints don't change.

## 0.7.1

- The 0.7.0 installers and packages called themselves 0.6.0. This version has the right number,
  so that updates install as they should. Everything new in 0.7.0 is in it.

## 0.7.0

**Snapping**
- Drag a picture, shape, text box, signature or table and it lines up by itself with the
  margins, the middle of the page, other objects and table borders. A pink guide shows what it
  lined up with. In PDFs, lines of text also line up with each other. Hold Alt to drag freely,
  or turn it off in Settings.
- A dragged table column border sticks where columns get equally wide, and to the borders of
  other tables and the margins. The widths are shown while you drag. Row borders stick where
  rows get equally tall.

**Select and move several things at once**
- Drag a box around pictures, shapes and text boxes (start beside the page or in its margins),
  or Shift+click or Ctrl+click them one by one. Then drag, nudge, copy or delete them together.
  In a PDF this works for lines of text and signatures too, and Ctrl+A selects the whole page.
- Right-click them to line them up by a side or their middles, or to space them evenly. In
  documents they can also be grouped into one.
- Hold Ctrl and drag to select several separate pieces of text, or Ctrl+double-click words, and
  format, copy or delete them together.
- Drag selected text to move it; hold Ctrl to drag a copy.
- Copied shapes now paste, next to the originals. (Copying a shape alone used to paste nothing.)

**Tables that grow with a click**
- Point at a table and a + strip appears along its right and bottom edges: click it to add a
  column or a row at the end.
- Point just above a column border, or just left of a row border, for a + that adds one there.
- Drag the handle at a table's top-left corner to move the whole table; click it to select it.

**Easier to work with**
- Pictures, shapes and signatures move in one go: press and drag, without selecting them first.
  The object itself follows the pointer, and Esc puts it back.
- Text boxes can be moved by their border and resized from their handles.
- Pictures, shapes and text boxes resize from the side you drag, with their size shown.
- Arrow keys nudge a selected object that floats on the page (Shift for bigger steps).
- Find highlights every match in the document, the selected one in orange, and typing a longer
  word keeps looking from the same place.
- Less work per key press: only the part of a page that changed is drawn again. (Lithora was
  meant to do this already, but redrew the whole page.)
- In a PDF, what you drag now follows the pointer, not only its frame.

## 0.6.0

**Open, edit and sign PDFs**
- Open a PDF like any document (drop it on the window, or File > Open). It opens in its own
  tab, drawn exactly as the PDF is.
- Click a line to change its text. Lithora keeps the PDF's own font, size and colour, and
  everything else on the page stays where it was. Bold, italic, underline, colour, size and
  font can be changed for the line or for selected letters.
- Click a picture or shape to move it, resize it from its handles, or delete it. Arrow keys
  nudge it.
- Add text anywhere with the Add text tool, and place your saved signature with Sign.
- A Fonts panel, like the Missing Fonts dialogs of InDesign and Photoshop, lists every font
  the PDF uses and how it stands: missing, in the PDF (all of it or only the letters used),
  a standard PDF font, or installed. A missing font can be found (pick its font file, which
  Lithora keeps for next time) or replaced with an installed font; the page is drawn in it at
  once, and saving puts that font into the PDF so other PDF readers show it the same way.
- When a PDF uses fonts this computer doesn't have, a notice says so, and the Fonts button
  shows how many.
- New letters a PDF's font doesn't hold (PDFs often keep only the letters they use) are drawn
  in a similar installed font, and the line says which font is missing.
- Save As writes the original file with the changes added, so bookmarks, links and forms are
  kept. Undo and Redo work across saves.
- Print a PDF, with copies and page ranges, from its tab.
- Password-protected PDFs open with their password and are saved with it.

## 0.5.6

- Proofread messages now appear in the interface's language (English, Russian or Armenian),
  not in the language of the text they are about.
- Text in table cells is no longer asked to start with a capital letter, so forms stop
  filling up with false grammar marks.
- A fix that puts in one space now says so ("␣ one space"), instead of showing an empty button.
- Update errors (no internet, a failed download) are explained in your language.
- The update prompt lists what's new in the version it offers.
- On narrower windows the History, Settings and Spelling buttons show only their icons, so
  the document's name keeps its room (most noticeable in Armenian).
- The View tab's zoom menu is called "Zoom", so it no longer reads "100%" twice next to the
  100% button.
- The AutoRecover note on the File tab only shows on wide windows, where it fits.
- The side panel's History, Comments and Proofread tabs no longer push the close button out
  of sight: the open tab shows its name, the others their icons.
- Releases carry only the four installers the download table lists (the unused .msi is gone).

## 0.5.5

- A click in the part of a table row carried over to the next page scrolls to that cell's
  text, so you can see where you're typing.

## 0.5.4

- Clicks on the part of a table row carried over to the next page land in the right cell.

## 0.5.3

- Click anywhere in a table cell to type in it, like a spreadsheet.
- Drag cell borders to resize columns and rows; double-click a border to fit the column.
- Click just above a column or left of a row to select it.
- F7 and the Proofread panel scroll to the mistake and flash it.
- File names like ".docx" no longer break in the middle in narrow cells.

## 0.5.2

- The signature window has undo and redo for strokes (Ctrl+Z, Ctrl+Y).

## 0.5.1

- Each tab remembers where you scrolled.
- Vertical alignment button on the Home tab.
- Drag a tab out to open the document in its own window.
- Saving to RTF keeps spacing, fonts, headers and footers much closer to the original.

## 0.5.0

- New View, Design and References tabs.
- Font, Paragraph and Page setup dialogs, a navigation pane and read mode.
- Table of contents, footnotes, captions and cross-references.
- Shapes, equations, watermarks, page color and borders.
- Password-protected files, an English thesaurus, document compare and templates.
- Paste options and print preview.

## 0.4.1

- The font list scrolls itself and is easier to click.

## 0.4.0

- Updates are signed, and Lithora installs only updates signed by its own key.
- Opening a file while Lithora is running adds it to the open window.
- Word, RTF and OpenDocument files can open with Lithora from the file manager.
- Ctrl + mouse wheel zooms; the start-up update check can be turned off in Settings.

## 0.3.5

- Windows: one logo in the title area, with Lithora's own minimize, maximize and close buttons.

## 0.3.4

- AutoSave setting for the recovery copy, Change case (Shift+F3) and slimmer scrollbars.

## 0.3.3

- Proofread panel with grammar and style checks, and Fix all misspellings.

## 0.3.2

- Faster typing: letters appear sooner and the caret glides.

## 0.3.1

- Lithora opens maximized the first time, then the way you last closed it.

## 0.3.0

- Printing, spell check in English, Russian and Armenian, a right-click menu, find and replace,
  Table and Header & Footer tabs, drawn signatures, the History panel, comments, tracked
  changes, crash recovery and Recent files.
