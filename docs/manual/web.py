"""Builds the user manual as a web page, from the same words as the Word file. Usage: python web.py [folder]
Needs Pillow only. Without a folder it goes where the web version of the app finds it."""
import re
import sys
import xml.etree.ElementTree as XML
from html import escape
from pathlib import Path

from PIL import Image

import text
from equations import MATH, m
from numbering import PIECES, Numbering

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
VERSION = re.search(r'^version = "(.+)"', (ROOT / "Cargo.toml").read_text("utf8"), re.M)[1]
# What is different for readers who use the app in a browser. The rest of the manual is about the desktop app.
WEB_NOTE = "**Using ZDS Studio in a browser?** This guide is about the Windows app. The online version works the same way; {browser} lists the few differences."
UPRIGHT = {"ln", "log", "exp", "with", "or", "in", "squared", "absolute", "shuffled", "between", "within", "mean", "CMI", "MEI", "ANMR", "BIC", "AIC", "MS"}


def letters(words):
    """Text of an equation, as the numbers, names and signs of MathML."""
    out = []
    for piece in re.findall(r"\s{2,}|\d+|[^\W\d_]+|\S", words):
        # Signs bring their own room, but words do not. Wide gaps part equations on one line.
        if piece.isspace(): out.append('<mspace width="2em"/>')
        elif piece.isdigit(): out.append(f"<mn>{piece}</mn>")
        elif piece in ("ln", "log", "in"): out.append(f'<mspace width="0.2em"/><mi mathvariant="normal">{piece}</mi><mspace width="{0 if piece == "log" else 0.2}em"/>')
        elif piece in UPRIGHT: out.append(f'<mi mathvariant="normal">{piece}</mi>')
        elif piece.isalpha(): out += [f"<mi>{letter}</mi>" for letter in piece]
        else: out.append(f"<mo{' stretchy="false"' if piece in '()' else ''}>{escape(piece)}</mo>")
    return "".join(out)


def mathml(parts, block=False):
    def one(e):
        name = e.tag.split("}")[1]
        inner = {c.tag.split("}")[1]: c for c in e}
        def of(key): return f"<mrow>{''.join(map(one, inner[key]))}</mrow>"
        def says(key, usual):
            found = next((c for c in e.iter() if c.tag.endswith("}" + key)), None)
            return usual if found is None else next(iter(found.attrib.values()))
        match name:
            case "r": return letters(inner["t"].text)
            case "sSub": return f"<msub>{of('e')}{of('sub')}</msub>"
            case "sSup": return f"<msup>{of('e')}{of('sup')}</msup>"
            case "f": return f"<mfrac>{of('num')}{of('den')}</mfrac>"
            case "rad": return f"<msqrt>{of('e')}</msqrt>"
            case "bar": return f'<mrow class="bar">{of("e")}</mrow>'
            case "nary": return f'<munder><mo movablelimits="false">∑</mo>{of("sub")}</munder>{of("e")}'
            case "d": return f'<mrow><mo fence="true">{escape(says("begChr", "("))}</mo>{of("e")}<mo fence="true">{escape(says("endChr", ")"))}</mo></mrow>'
        raise ValueError(f"no way to show {name}")
    root = XML.fromstring(f"<all {MATH}>{''.join(m(p) for p in parts)}</all>")
    return f'<math{" display=\"block\"" if block else ""}><mrow>{"".join(map(one, root))}</mrow></math>'


class Page(Numbering):
    def __init__(self, folder):
        super().__init__()
        self.folder, self.html, self.contents, self.ids = folder, [], [], set()
        folder.mkdir(parents=True, exist_ok=True)

    def add(self, html): self.html.append(html)

    def write(self, words):
        out = []
        for piece in PIECES.split(words):
            if piece.startswith("**"): out.append(f"<strong>{escape(piece[2:-2])}</strong>")
            elif piece.startswith("*") and len(piece) > 2: out.append(f"<em>{escape(piece[1:-1])}</em>")
            elif piece.startswith("`"): out.append(f"<code>{escape(piece[1:-1])}</code>")
            elif piece.startswith("[") and "](" in piece:
                shown, address = piece[1:-1].split("](", 1)
                out.append(f'<a href="{escape(address)}" rel="noopener">{escape(shown)}</a>')
            elif piece.startswith("{"):
                self.used.append(piece[1:-1]); out.append(f"\0{piece[1:-1]}\0")
            else: out.append(re.sub(r"Appendix ([A-E])\b", r'<a href="#appendix-\1">Appendix \1</a>', escape(piece)))
        return "".join(out)

    def heading(self, level, words, key):
        name = key or re.sub(r"[^a-z0-9]+", "-", words.lower()).strip("-")
        assert name not in self.ids, f"two places are called {name}"
        self.ids.add(name)
        self.contents.append((level, name, words))
        self.add(f'<h{level} id="{name}">{escape(words)} <a class="here" href="#{name}" aria-label="Link to this section">#</a></h{level}>')

    def h1(self, title, letter=None): self.heading(1, self.next_chapter(title, letter), f"appendix-{letter}" if letter else None)
    def h2(self, title, key=None): self.heading(2, f"{self.next_section(key)} {title}", key)
    def h3(self, title, key=None): self.heading(3, f"{self.next_part(key)} {title}", key)

    def p(self, *texts):
        for words in texts: self.add(f"<p>{self.write(words)}</p>")

    def items(self, kind, texts): self.add(f"<{kind}>{''.join(f'<li>{self.write(x)}</li>' for x in texts)}</{kind}>")
    def bullets(self, *texts): self.items("ul", texts)
    def steps(self, *texts): self.items("ol", texts)
    def note(self, words): self.add(f'<p class="note">{self.write(words)}</p>')
    def code(self, words): self.add(f'<pre tabindex="0"><code>{escape(words.strip(chr(10)))}</code></pre>')
    def equation(self, *parts): self.add(f'<div class="equation" tabindex="0">{mathml(parts, True)}</div>')

    def figure(self, key, words, width, *names, crop=None, alt=None):
        names = names or [key]
        widths = width if isinstance(width, (list, tuple)) else [width] * len(names)
        about = escape(alt or re.sub(r"[*`{}]", "", words))
        pictures = []
        for i, (name, w) in enumerate(zip(names, widths)):
            file, (across, down) = self.picture(name, crop if i == 0 else None)
            # The text of the Word file is 16 cm wide.
            pictures.append(f'<a href="{file}" style="flex: 0 1 {w / 16:.0%}"><img src="{file}" width="{across}" height="{down}" alt="{about}" loading="lazy"></a>')
        self.add(f'<figure id="{key}"><div>{"".join(pictures)}</div><figcaption><b>{self.next_item("Figure", key)}:</b> {self.write(words)}</figcaption></figure>')

    def picture(self, name, crop):
        image = Image.open(HERE / "images" / f"{name}.png").convert("RGB")
        if crop: image = image.crop((0, 0, image.width, int(image.height * crop)))
        file = f"{name}{f'-{crop}' if crop else ''}.webp"
        image.quantize(256, dither=Image.Dither.NONE).convert("RGB").save(self.folder / file, lossless=True, method=6)
        return file, image.size

    def table(self, key, caption, widths, head, rows):
        def cell(x): return mathml(x) if isinstance(x, tuple) else self.write(x)
        cols = "".join(f'<col style="width: {w / sum(widths):.0%}">' for w in widths)
        self.add(f'<div class="table" id="{key}" tabindex="0"><table><caption><b>{self.next_item("Table", key)}:</b> {self.write(caption)}</caption><colgroup>{cols}</colgroup>'
                 f'<thead><tr>{"".join(f"<th scope=col>{escape(h)}</th>" for h in head)}</tr></thead><tbody>'
                 + "".join(f"<tr>{''.join(f'<td>{cell(x)}</td>' for x in row)}</tr>" for row in rows) + "</tbody></table></div>")

    def finish(self):
        self.check()
        body = re.sub(r"\0([\w-]+)\0", lambda k: f'<a href="#{k[1]}">{self.known[k[1]]}</a>', "\n".join(self.html))
        page = (HERE / "web.html").read_text("utf8")
        for name, value in (("contents", self.menu()), ("body", body), ("version", VERSION)): page = page.replace(f"<!--{name}-->", value)
        (self.folder / "index.html").write_text(page, "utf8", newline="\n")
        (self.folder / "logo.svg").write_bytes((ROOT / "app/src/lib/logo.svg").read_bytes())
        return len(self.contents)

    def menu(self):
        """Chapters that open to show their sections. Smaller headings are found by searching."""
        out = []
        for level, name, words in self.contents:
            link = f'<a href="#{name}">{escape(words)}</a>'
            if level == 1: out.append(("</ul></details>" if out else "") + f"<details><summary>{link}</summary><ul>")
            elif level == 2: out.append(f"<li>{link}</li>")
        return "".join(out) + "</ul></details>"


if __name__ == "__main__":
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "app/web-files/guide"
    d = Page(folder)
    d.note(WEB_NOTE)
    text.write(d, VERSION)
    d.add('<section class="end"><h2>Acknowledgements</h2>')
    d.p(*text.ACKNOWLEDGEMENTS)
    d.add("<h2>Abbreviations</h2><dl>" + "".join(f"<dt>{a}</dt><dd>{escape(b)}</dd>" for a, b in text.ABBREVIATIONS) + "</dl></section>")
    sections = d.finish()
    print(f"{folder}: {sections} sections, {sum(f.stat().st_size for f in folder.iterdir()) / 1e6:.1f} MB")
