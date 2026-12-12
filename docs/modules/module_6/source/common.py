"""Shared helpers for the Module 6 code guidebook."""

import manual_kit as mk
from reportlab.platypus import KeepTogether

_raw = getattr(mk, "code_inline")
H2, H3, P, ui = mk.H2, mk.H3, mk.P, mk.ui


def esc(t):
    return t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def cin(t):
    """Inline code with ReportLab-unsafe characters escaped."""
    return _raw(esc(t))


def fn(name, sig, *paras, extra=()):
    """One function entry: heading, signature block, explanation paragraphs, optional flowables.

    sig: a string or a list of lines (raw Rust; the kit escapes it). paras: ReportLab markup."""
    lines = sig if isinstance(sig, list) else [sig]
    # nested KeepTogether blocks force page breaks, so the code block is flattened into one group
    head = [H3(esc(name))] + list(mk.code(lines)._content) + ([P(paras[0])] if paras else [])
    return [KeepTogether(head)] + [P(p) for p in paras[1:]] + list(extra)


def formula(t):
    """A centred formula line in italic serif."""
    return P(f"<i>{t}</i>", "formula")


def src(path):
    return cin(f"src/{path}")
