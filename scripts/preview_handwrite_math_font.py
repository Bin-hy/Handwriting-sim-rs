#!/usr/bin/env python3
"""生成 Handwrite Math 多风格 SVG/HTML 预览（不依赖 PIL）。

用法：
    python scripts/preview_handwrite_math_font.py [out.html] [font1.ttf font2.ttf ...]

默认输出全部 5 个内置风格到 /tmp/latex-math-samples/font_preview.html。
"""

from __future__ import annotations

import html
import pathlib
import sys
import unicodedata

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.ttLib import TTFont

ROOT = pathlib.Path(__file__).resolve().parent
FONT_DIR = ROOT.parent / "crates" / "core" / "assets" / "fonts"
DEFAULT_OUT = pathlib.Path("/tmp/latex-math-samples/font_preview.html")
DEFAULT_FONTS = [
    FONT_DIR / "HandwriteMath-Regular.ttf",
    FONT_DIR / "HandwriteMath-Slanted.ttf",
    FONT_DIR / "HandwriteMath-Bold.ttf",
    FONT_DIR / "HandwriteMath-Neat.ttf",
    FONT_DIR / "HandwriteMath-Casual.ttf",
]


def render_font(path: pathlib.Path) -> tuple[str, str, int]:
    font = TTFont(path)
    glyph_set = font.getGlyphSet()
    cmap = font.getBestCmap()
    family = font["name"].getDebugName(1) or path.stem
    style = font["name"].getDebugName(2) or ""
    cells = []
    for cp in sorted(cmap):
        ch = chr(cp)
        name = cmap[cp]
        pen = SVGPathPen(glyph_set)
        glyph_set[name].draw(pen)
        try:
            uname = unicodedata.name(ch)
        except ValueError:
            uname = ""
        cells.append(
            f'<div class="cell"><svg viewBox="0 0 1000 1100" aria-label="{html.escape(uname)}">'
            f'<g transform="translate(0,800) scale(1,-1)"><path d="{pen.getCommands()}"/></g></svg>'
            f'<div class="label">{html.escape(ch)} · U+{cp:04X}<br>{html.escape(uname)}</div></div>'
        )
    title = f"{family} {style}".strip()
    return title, "".join(cells), len(cmap)


def main() -> int:
    args = sys.argv[1:]
    out_path = pathlib.Path(args[0]) if args and args[0].endswith(".html") else DEFAULT_OUT
    fonts = [pathlib.Path(a) for a in args if a.endswith(".ttf")] or DEFAULT_FONTS
    sections = []
    for path in fonts:
        title, cells, count = render_font(path)
        sections.append(
            f'<section><h2>{html.escape(title)}<span>{count} glyphs</span></h2>'
            f'<div class="grid">{cells}</div></section>'
        )

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(
        f"""<!doctype html><meta charset="utf-8"><title>Handwrite Math Symbols</title>
<style>
body{{background:#f6f4ef;color:#222;font-family:-apple-system,"PingFang SC",sans-serif;margin:24px}}
h1{{font-size:18px;font-weight:600;margin:0 0 4px}}p{{color:#666;margin:0 0 20px;font-size:13px}}
h2{{font-size:15px;margin:28px 0 10px;display:flex;align-items:center;gap:8px}}
h2 span{{font-size:11px;color:#8a8176;font-weight:400}}
.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(145px,1fr));gap:10px}}
.cell{{background:#fff;border:1px solid #e3ded4;border-radius:8px;padding:10px;text-align:center}}
svg{{width:105px;height:116px;overflow:visible}}path{{fill:#171310}}
.label{{font-size:10px;color:#8a8176;line-height:1.35;margin-top:4px}}
</style>
<h1>Handwrite Math Symbols · 5 styles</h1>
<p>SVG 轮廓预览 · OFL-1.1 · 生成脚本 scripts/generate_handwrite_math_font.py</p>
{''.join(sections)}""",
        encoding="utf-8",
    )
    print(f"wrote {out_path} ({len(fonts)} styles)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
