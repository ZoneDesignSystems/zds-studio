"""Builds the user manual as a Word file, and as the PDF that comes with the app. Usage: python build.py [--force]
Needs python-docx and Pillow; Word fills in the page numbers. See README.md here."""
import re
import sys
from pathlib import Path

import docx
import text
from word import Manual

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT, MADE = HERE.parent / "ZDS_Studio_User_Manual.docx", "made by docs/manual/build.py"
VERSION = re.search(r'^version = "(.+)"', (ROOT / "Cargo.toml").read_text("utf8"), re.M)[1]
DATE = "December 2026"

# Word puts its user's name here when someone saves the file by hand.
if OUT.exists() and "--force" not in sys.argv and docx.Document(OUT).core_properties.last_modified_by != MADE:
    sys.exit(f"{OUT.name} was edited in Word. Copy those changes into text.py first, then use --force.")

d = Manual(VERSION, HERE / "images")
d.cover("Konstantinos Daras", DATE, HERE / "images/logo.png", "design-equal")
d.front("Contents", 'TOC \\o "1-3" \\h \\z')
d.doc.add_paragraph("Acknowledgements", style="Front Heading")
d.p(*text.ACKNOWLEDGEMENTS)
d.front("Figures", 'TOC \\h \\z \\t "Figure Caption,1"')
d.front("Tables", 'TOC \\h \\z \\t "Table Caption,1"')
d.doc.add_paragraph("Abbreviations", style="Front Heading")
for a, b in text.ABBREVIATIONS:
    p = d.doc.add_paragraph(); p.paragraph_format.tab_stops.add_tab_stop(docx.shared.Cm(2.5)); p.paragraph_format.space_after = docx.shared.Pt(3)
    p.add_run(a).bold = True; p.add_run("\t" + b)

text.write(d, VERSION)
info = d.doc.core_properties
info.title, info.author, info.subject, info.comments, info.keywords = f"ZDS Studio {VERSION} User Manual", "Konstantinos Daras", "User manual", "", ""
d.finish(OUT)

# Word works out the contents and page numbers, in a copy of its own that leaves open documents alone.
import win32com.client
word = win32com.client.DispatchEx("Word.Application")
try:
    word.Visible, word.DisplayAlerts = False, 0
    file = word.Documents.Open(str(OUT))
    for _ in range(2):
        for contents in list(file.TablesOfContents): contents.Update()
        file.Fields.Update()
    file.Save()
    # A PDF, with headings as bookmarks.
    file.ExportAsFixedFormat(str(OUT.with_suffix(".pdf")), 17, CreateBookmarks=1)
    print(file.ComputeStatistics(2), "pages")
    file.Close(False)
finally:
    word.Quit()
done = docx.Document(OUT)
done.core_properties.last_modified_by = MADE
done.save(OUT)
print(OUT, f"{OUT.stat().st_size / 1e6:.1f} MB")
