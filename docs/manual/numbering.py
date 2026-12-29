"""Numbers of sections, figures and tables, the same in the Word file and on the web page."""
import re

# **bold**, *italic*, `code`, [words](address) and {key} for the number of a section, figure or table.
PIECES = re.compile(r"(\*\*.+?\*\*|\*[^*]+?\*|`.+?`|\[[^\]]+\]\([^)]+\)|\{[\w-]+\})")


class Numbering:
    def __init__(self):
        self.chapter, self.section, self.part, self.counts = "0", 0, 0, {}
        self.known, self.used = {}, []

    def next_chapter(self, title, letter=None):
        self.chapter = letter or str(int(self.chapter) + 1)
        self.section, self.part, self.counts = 0, 0, {}
        return f"Appendix {letter}: {title}" if letter else f"{self.chapter}. {title}"

    def next_section(self, key=None):
        self.section, self.part = self.section + 1, 0
        return self._known(key, f"{self.chapter}.{self.section}")

    def next_part(self, key=None):
        self.part += 1
        return self._known(key, f"{self.chapter}.{self.section}.{self.part}")

    def _known(self, key, number):
        if key: self.known[key] = f"Section {number}"
        return number

    def next_item(self, kind, key):
        self.counts[kind] = self.counts.get(kind, 0) + 1
        self.known[key] = f"{kind} {self.chapter}.{self.counts[kind]}"
        return self.known[key]

    def check(self):
        missing = set(self.used) - set(self.known)
        assert not missing, f"no such figure, table or section: {missing}"
