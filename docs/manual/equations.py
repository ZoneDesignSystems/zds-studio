"""Equations as Word writes them (OMML). web.py turns them into MathML."""

MATH = 'xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"'


def esc(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def t(text, plain=False):
    style = '<m:rPr><m:sty m:val="p"/></m:rPr>' if plain else ""
    return f'<m:r>{style}<m:t xml:space="preserve">{esc(text)}</m:t></m:r>'


def m(part):
    return part if part.startswith("<") else t(part)


def sub(a, b): return f"<m:sSub><m:e>{m(a)}</m:e><m:sub>{m(b)}</m:sub></m:sSub>"
def sup(a, b): return f"<m:sSup><m:e>{m(a)}</m:e><m:sup>{m(b)}</m:sup></m:sSup>"
def frac(a, b): return f"<m:f><m:num>{m(a)}</m:num><m:den>{m(b)}</m:den></m:f>"
def root(a): return f'<m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e>{m(a)}</m:e></m:rad>'
def bar(a): return f'<m:bar><m:barPr><m:pos m:val="top"/></m:barPr><m:e>{m(a)}</m:e></m:bar>'
def inside(a, left="(", right=")"): return f'<m:d><m:dPr><m:begChr m:val="{left}"/><m:endChr m:val="{right}"/></m:dPr><m:e>{m(a)}</m:e></m:d>'
def size(a): return inside(a, "|", "|")
def total(under, body): return f'<m:nary><m:naryPr><m:chr m:val="∑"/><m:limLoc m:val="undOvr"/><m:supHide m:val="1"/></m:naryPr><m:sub>{m(under)}</m:sub><m:sup/><m:e>{m(body)}</m:e></m:nary>'
