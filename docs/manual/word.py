"""Pieces that the manual is put together from: headings, pictures, tables and equations."""
import re
from docx import Document
from docx.enum.section import WD_SECTION
from docx.enum.style import WD_STYLE_TYPE
from docx.enum.table import WD_TABLE_ALIGNMENT
from docx.enum.text import WD_ALIGN_PARAGRAPH as ALIGN, WD_BREAK
from docx.oxml import OxmlElement, parse_xml
from docx.oxml.ns import qn
from docx.shared import Cm, Pt, RGBColor
from docx.text.run import Run
from equations import MATH, m
from numbering import PIECES, Numbering

NAVY, BLUE, PALE = "17375E", "2E5E9E", "E8EFF8"


def colour(text):
    return RGBColor.from_string(text)


class Manual(Numbering):
    def __init__(self, version, images):
        super().__init__()
        self.doc, self.images, self.version, self.marks = Document(), images, version, 0
        self._styles()

    def _styles(self):
        styles = self.doc.styles
        base = styles["Normal"]
        base.font.name, base.font.size = "Calibri", Pt(11)
        base.paragraph_format.space_after, base.paragraph_format.line_spacing = Pt(8), 1.12
        sizes = {"Heading 1": (18, 0, 10), "Heading 2": (14, 16, 5), "Heading 3": (12, 12, 4)}
        for name, (points, before, after) in sizes.items():
            s = styles[name]
            s.font.name, s.font.size, s.font.bold, s.font.color.rgb = "Cambria", Pt(points), True, colour(BLUE)
            s.element.rPr.rFonts.attrib.clear()
            for kind in ("ascii", "hAnsi", "cs", "eastAsia"):
                s.element.rPr.rFonts.set(qn("w:" + kind), "Cambria")
            s.paragraph_format.space_before, s.paragraph_format.space_after, s.paragraph_format.keep_with_next = Pt(before), Pt(after), True
        styles["Heading 1"].paragraph_format.page_break_before = True
        styles["Heading 3"].font.italic = True
        for name in ("Figure Caption", "Table Caption"):
            s = styles.add_style(name, WD_STYLE_TYPE.PARAGRAPH)
            s.base_style, s.font.size = base, Pt(9.5)
            s.paragraph_format.alignment = ALIGN.CENTER
            s.paragraph_format.space_before, s.paragraph_format.space_after = Pt(4), Pt(12)
        styles["Table Caption"].paragraph_format.keep_with_next = True
        styles["Table Caption"].paragraph_format.space_after = Pt(4)
        plain = styles.add_style("Front Heading", WD_STYLE_TYPE.PARAGRAPH)
        plain.base_style, plain.font.name, plain.font.size, plain.font.bold = base, "Cambria", Pt(18), True
        plain.font.color.rgb, plain.paragraph_format.page_break_before = colour(BLUE), True
        code = styles.add_style("Code", WD_STYLE_TYPE.PARAGRAPH)
        code.base_style, code.font.name, code.font.size = base, "Consolas", Pt(9)
        code.paragraph_format.space_after, code.paragraph_format.line_spacing, code.paragraph_format.left_indent = Pt(0), 1.0, Cm(0.3)
        code.element.get_or_add_pPr().append(parse_xml(f'<w:shd xmlns:w="{base.element.nsmap["w"]}" w:val="clear" w:color="auto" w:fill="F2F4F7"/>'))
        for name in ("List Bullet", "List Number"):
            styles[name].paragraph_format.space_after = Pt(3)

    # Text. **bold**, *italic*, `code`, [words](address) and {key} for the number of a figure or table.
    def write(self, p, text):
        for piece in PIECES.split(text):
            if piece.startswith("**"): p.add_run(piece[2:-2]).bold = True
            elif piece.startswith("*") and len(piece) > 2: p.add_run(piece[1:-1]).italic = True
            elif piece.startswith("`"):
                r = p.add_run(piece[1:-1]); r.font.name, r.font.size = "Consolas", Pt(9.5)
            elif piece.startswith("[") and "](" in piece: self._link(p, *piece[1:-1].split("](", 1))
            elif piece.startswith("{"):
                self.used.append(piece[1:-1]); self._cross(p, piece[1:-1])
            elif piece: p.add_run(piece)
        return p

    def _link(self, p, words, address):
        link = OxmlElement("w:hyperlink")
        link.set(qn("r:id"), self.doc.part.relate_to(address, "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", is_external=True))
        r = p.add_run(words); r.font.color.rgb, r.font.underline = colour("0B5CAD"), True
        link.append(r._r); p._p.append(link)

    def _cross(self, p, key):
        link = OxmlElement("w:hyperlink"); link.set(qn("w:anchor"), "x_" + key.replace("-", "_"))
        r = p.add_run("{" + key + "}"); link.append(r._r); p._p.append(link)

    def _mark(self, p, key):
        self.marks += 1
        start, end = OxmlElement("w:bookmarkStart"), OxmlElement("w:bookmarkEnd")
        for e in (start, end): e.set(qn("w:id"), str(self.marks))
        start.set(qn("w:name"), "x_" + key.replace("-", "_"))
        p._p.insert(1 if p._p.pPr is not None else 0, start); p._p.append(end)

    def h1(self, title, letter=None):
        self.doc.add_heading(self.next_chapter(title, letter), 1)

    def h2(self, title, key=None):
        p = self.doc.add_heading(f"{self.next_section(key)} {title}", 2)
        if key: self._mark(p, key)

    def h3(self, title, key=None):
        p = self.doc.add_heading(f"{self.next_part(key)} {title}", 3)
        if key: self._mark(p, key)

    def p(self, *texts):
        for text in texts:
            p = self.write(self.doc.add_paragraph(), text); p.alignment = ALIGN.LEFT

    def bullets(self, *texts):
        for text in texts: self.write(self.doc.add_paragraph(style="List Bullet"), text)
        self.doc.paragraphs[-1].paragraph_format.space_after = Pt(8)

    def steps(self, *texts):
        """A numbered list that starts again from 1."""
        numbering = self.doc.part.numbering_part.element
        style = self.doc.styles["List Number"].element.pPr.numPr.numId.val
        abstract = [n for n in numbering.findall(qn("w:num")) if n.get(qn("w:numId")) == str(style)][0].find(qn("w:abstractNumId")).get(qn("w:val"))
        new = numbering.add_num(int(abstract)); new.add_lvlOverride(0).add_startOverride(1)
        for text in texts:
            p = self.write(self.doc.add_paragraph(style="List Number"), text)
            number = p._p.get_or_add_pPr().get_or_add_numPr()
            number.get_or_add_numId().val = new.numId; number.get_or_add_ilvl().val = 0
        p.paragraph_format.space_after = Pt(8)

    def note(self, text):
        table = self.doc.add_table(1, 1); table.alignment = WD_TABLE_ALIGNMENT.CENTER
        cell = table.cell(0, 0); self._shade(cell, PALE); self._borders(table, left=BLUE)
        p = self.write(cell.paragraphs[0], text); p.paragraph_format.space_before = p.paragraph_format.space_after = Pt(4)
        self._gap()

    def code(self, text):
        lines = text.strip("\n").split("\n")
        for line in lines: self.doc.add_paragraph(line, style="Code")
        self.doc.paragraphs[-1].paragraph_format.space_after = Pt(10)

    def equation(self, *parts):
        self.doc.paragraphs[-1].paragraph_format.keep_with_next = True
        p = self.doc.add_paragraph(); p.paragraph_format.space_after = Pt(8)
        p._p.append(parse_xml(f'<m:oMathPara {MATH}><m:oMath>{"".join(m(x) for x in parts)}</m:oMath></m:oMathPara>'))

    def _gap(self):
        p = self.doc.add_paragraph(); p.paragraph_format.space_after = Pt(4); p.paragraph_format.line_spacing = 0.6

    def _caption(self, kind, key, text):
        number = self.next_item(kind, key)
        p = self.doc.add_paragraph(style=f"{kind} Caption")
        p.add_run(number + ": ").bold = True; self.write(p, text); self._mark(p, key)

    def figure(self, key, text, width, *names, crop=None, alt=None):
        """One picture, or a few side by side. Widths are in cm. `crop` keeps this share of the height."""
        p = self.doc.add_paragraph(); p.alignment = ALIGN.CENTER
        p.paragraph_format.keep_with_next, p.paragraph_format.space_after = True, Pt(0)
        p.paragraph_format.line_spacing = 1.0
        widths = width if isinstance(width, (list, tuple)) else [width] * len(names or [key])
        for i, (name, w) in enumerate(zip(names or [key], widths)):
            if i: p.add_run("   ")
            shape = p.add_run().add_picture(self._picture(name, crop if i == 0 else None), width=Cm(w))
            shape._inline.docPr.set("descr", alt or re.sub(r"[*`{}]", "", text)); shape._inline.docPr.set("name", name)
            line = parse_xml('<a:ln xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" w="6350"><a:solidFill><a:srgbClr val="B8C2CF"/></a:solidFill></a:ln>')
            shape._inline.graphic.graphicData.pic.spPr.append(line)
        self._caption("Figure", key, text)

    def _picture(self, name, crop):
        """Fewer colours make the file several times smaller, and look the same."""
        import io
        from PIL import Image
        image = Image.open(self.images / f"{name}.png").convert("RGB")
        if crop: image = image.crop((0, 0, image.width, int(image.height * crop)))
        data = io.BytesIO(); image.quantize(256, dither=Image.Dither.NONE).save(data, "PNG", optimize=True); data.seek(0)
        return data

    def _shade(self, cell, fill):
        cell._tc.get_or_add_tcPr().append(parse_xml(f'<w:shd xmlns:w="{cell._tc.nsmap["w"]}" w:val="clear" w:color="auto" w:fill="{fill}"/>'))

    def _borders(self, table, left=None):
        w = table._tbl.nsmap["w"]
        if left: inner = f'<w:left w:val="single" w:sz="24" w:space="0" w:color="{left}"/>'
        else: inner = "".join(f'<w:{s} w:val="single" w:sz="4" w:space="0" w:color="B8C2CF"/>' for s in ("top", "left", "bottom", "right", "insideH", "insideV"))
        table._tbl.tblPr.append(parse_xml(f'<w:tblBorders xmlns:w="{w}">{inner}</w:tblBorders>'))

    def table(self, key, caption, widths, head, rows):
        self._caption("Table", key, caption)
        table = self.doc.add_table(1, len(head)); table.alignment, table.autofit = WD_TABLE_ALIGNMENT.CENTER, False
        self._borders(table)
        for cell, text in zip(table.rows[0].cells, head):
            self._shade(cell, NAVY); r = cell.paragraphs[0].add_run(text); r.bold, r.font.color.rgb = True, colour("FFFFFF")
        repeat = OxmlElement("w:tblHeader"); table.rows[0]._tr.get_or_add_trPr().append(repeat)
        for row in rows:
            for cell, text in zip(table.add_row().cells, row):
                if isinstance(text, tuple): cell.paragraphs[0]._p.append(parse_xml(f'<m:oMath {MATH}>{"".join(m(x) for x in text)}</m:oMath>'))
                else: self.write(cell.paragraphs[0], text)
        for row in table.rows:
            whole = OxmlElement("w:cantSplit"); row._tr.get_or_add_trPr().append(whole)
            for cell, w in zip(row.cells, widths):
                cell.width = Cm(w)
                for p in cell.paragraphs:
                    p.paragraph_format.space_before = p.paragraph_format.space_after = Pt(2); p.paragraph_format.line_spacing = 1.0
                    for e in p._p.iter(qn("w:r")):
                        r = Run(e, p); r.font.size = r.font.size if r.font.name == "Consolas" else Pt(9.5)
        for column, w in zip(table.columns, widths): column.width = Cm(w)
        self._gap()

    def field(self, p, code):
        for kind, text in (("begin", None), (None, code), ("separate", None), (None, ""), ("end", None)):
            r = p.add_run()
            if kind: e = OxmlElement("w:fldChar"); e.set(qn("w:fldCharType"), kind)
            else: e = OxmlElement("w:instrText" if text else "w:t"); e.text = text; e.set(qn("xml:space"), "preserve")
            r._r.append(e)

    def front(self, title, code):
        self.doc.add_paragraph(title, style="Front Heading"); self.field(self.doc.add_paragraph(), code)

    def _band(self, p, space=0):
        """A blue band across the page, in three parts."""
        table = p.add_table(1, 3, Cm(21)) if hasattr(p, "is_linked_to_previous") else self.doc.add_table(1, 3)
        table.autofit = False; table.alignment = WD_TABLE_ALIGNMENT.CENTER
        for cell, w in zip(table.rows[0].cells, (1.2, 18.4, 1.2)):
            cell.width = Cm(w); self._shade(cell, NAVY)
        table._tbl.tblPr.append(parse_xml(f'<w:tblBorders xmlns:w="{table._tbl.nsmap["w"]}"><w:insideV w:val="single" w:sz="36" w:space="0" w:color="FFFFFF"/></w:tblBorders>'))
        table.rows[0].height = Cm(2.2)

    def cover(self, author, date, logo, picture):
        s = self.doc.sections[0]
        s.page_width, s.page_height = Cm(21), Cm(29.7)
        s.left_margin = s.right_margin = Cm(2.5); s.top_margin, s.bottom_margin = Cm(4), Cm(4)
        s.header_distance = s.footer_distance = Cm(0)
        self._band(s.header); self._band(s.footer)
        for part in (s.header, s.footer): part._element.remove(part.paragraphs[0]._p); part.add_paragraph().paragraph_format.space_after = Pt(0)
        p = self.doc.add_paragraph(); p.paragraph_format.space_before, p.paragraph_format.space_after = Pt(24), Pt(0)
        p.add_run().add_picture(str(logo), width=Cm(2.4)); p.runs[0]._r.xpath(".//wp:docPr")[0].set("descr", "Logo of ZDS Studio")
        r = p.add_run(f"  ZDS STUDIO {self.version}"); r.font.name, r.font.size = "Cambria", Pt(32)
        p = self.doc.add_paragraph(); r = p.add_run("User Manual"); r.font.name, r.font.size = "Cambria", Pt(18); p.paragraph_format.space_after = Pt(40)
        p = self.doc.add_paragraph(); p.alignment = ALIGN.CENTER; p.paragraph_format.space_after = Pt(50)
        p.add_run().add_picture(self._picture(picture, None), width=Cm(16)); p.runs[0]._r.xpath(".//wp:docPr")[0].set("descr", "The window of ZDS Studio with zones of England")
        p = self.doc.add_paragraph(); r = p.add_run(f"{author}\n{date}"); r.italic = True; r.font.name = "Cambria"
        s = self.doc.add_section(WD_SECTION.NEW_PAGE)
        s.top_margin, s.bottom_margin, s.header_distance, s.footer_distance = Cm(2.2), Cm(2.4), Cm(1.2), Cm(1.1)
        for part in (s.header, s.footer): part.is_linked_to_previous = False
        for old in s.footer.tables + s.header.tables: old._tbl.getparent().remove(old._tbl)
        table = s.footer.add_table(1, 2, Cm(16)); table.autofit = False
        table._tbl.tblPr.append(parse_xml(f'<w:tblBorders xmlns:w="{table._tbl.nsmap["w"]}"><w:top w:val="single" w:sz="6" w:space="0" w:color="{BLUE}"/></w:tblBorders>'))
        left, right = table.rows[0].cells; left.width, right.width = Cm(14.2), Cm(1.8)
        r = left.paragraphs[0].add_run("ZDS Studio – User Manual"); r.italic, r.font.color.rgb = True, colour(BLUE); left.paragraphs[0].alignment = ALIGN.RIGHT
        self._shade(right, NAVY); self.field(right.paragraphs[0], "PAGE"); right.paragraphs[0].alignment = ALIGN.CENTER
        for r in right.paragraphs[0].runs: r.bold, r.font.color.rgb = True, colour("FFFFFF")
        for c in (left, right): c.paragraphs[0].paragraph_format.space_after = Pt(0)
        s.footer._element.remove(s.footer.paragraphs[0]._p); s.footer.add_paragraph().paragraph_format.space_after = Pt(0)
        page = OxmlElement("w:pgNumType"); page.set(qn("w:start"), "1"); s._sectPr.append(page)

    def finish(self, path):
        self.check()
        for element in self.doc.element.body.iter(qn("w:t")):
            if element.text and element.text.startswith("{") and element.text[1:-1] in self.known: element.text = self.known[element.text[1:-1]]
        self.doc.save(path)
