# How the user manual is made

[`ZDS_Studio_User_Manual.docx`](../ZDS_Studio_User_Manual.docx) is built from the text in `text.py` and the pictures in
`images`. So is the web page that *Help* opens in the web version. Update it with every release, and whenever a screen, setting or method changes. Each workflow has a *Method*
section with its formulas and sources; keep them in step with the code.

1. **Text.** Edit `text.py`. The version comes from `Cargo.toml`; the date is at the top of `build.py`.
2. **Pictures of the app.** Build it so that a script can drive its window, by adding
   `"additionalBrowserArgs": "--remote-debugging-port=9333"` to the window settings through a separate file:
   `npx tauri build --no-bundle --config test.json`. Never publish that build. Put it in a folder as `test.exe`, with a copy of
   `demo`, an Excel file `extra.xlsx` with two sheets, one of them `Vacancies` with a column `LSOA21CD` for the England demo, and `small.gpkg`, a project of about 25 areas without results, with
   the fields `POP_TOTAL`, `DISABLED` and `N_EMP`. Then run
   `node screenshots.mjs <folder> images`. It needs `playwright-core`.
   The part `assistant` holds a real conversation: open LM Studio with a model loaded, and set `MODEL` to its name. It changes the model
   chosen in the app, and saves a project and its data in `ZDS Studio` in your documents. Look at both before, and put them back after.
3. **Pictures of the setup.** `python setup-screenshots.py <setup.exe> images`, on a computer where the app is not installed. It leaves the
   wizard before anything is installed.
4. **Build.** `python build.py` makes the Word file, and the PDF beside it that *Help* opens in the app. It needs Windows, Word,
   `python-docx`, `pywin32` and Pillow. Do this before `npm run tauri build`, which puts the PDF in the installers.

5. **Web page.** `python web.py` makes it in `app/web-files/guide`; `npm run engine` does this too. It needs only Pillow. The page
   itself, with its colours and search, is `web.html`, and what differs in the web version is at the top of `web.py`.

If someone has saved the manual in Word, `build.py` stops, so that their changes are not lost. Copy them into `text.py`, then
use `--force`.
