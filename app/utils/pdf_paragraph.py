"""ReportLab paragraph that prints a plain "&" as typed.

ReportLab reads paragraph text as markup, so "AT&T" printed as "AT&T;" and "A&copy" as "A©".
Tags and full entities such as "&amp;" keep working.
"""

import re

from reportlab.platypus import Paragraph as _Paragraph

_PLAIN_AND = re.compile(r"&(?!(?:[A-Za-z]\w*|#\d+|#[xX][0-9A-Fa-f]+);)")


class Paragraph(_Paragraph):
    def __init__(self, text, *args, **kwargs):
        if isinstance(text, str):
            text = _PLAIN_AND.sub("&amp;", text)
        super().__init__(text, *args, **kwargs)
