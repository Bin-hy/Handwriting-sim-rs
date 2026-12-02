#!/usr/bin/env python3
"""生成 Handwrite Math Symbols 手写数学符号字体（多风格）。

依赖：pip install fonttools
用法：
    python scripts/generate_handwrite_math_font.py [output_dir]

默认输出到 crates/core/assets/fonts/，批量生成 5 个风格：
    HandwriteMath-Regular.ttf
    HandwriteMath-Slanted.ttf
    HandwriteMath-Bold.ttf
    HandwriteMath-Neat.ttf
    HandwriteMath-Casual.ttf
"""

from __future__ import annotations

import pathlib
import sys
import zlib

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

ROOT = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))

from fontgen.geometry import Style, set_style, style_contours  # noqa: E402
from fontgen.glyphs import glyphs  # noqa: E402

UPEM = 1000
ASCENT = 800
DESCENT = -200
WIN_DESCENT = 300
VERSION = "0.2.0"

STYLES = [
    Style(
        family="Handwrite Math",
        style_name="Regular",
        file_name="HandwriteMath-Regular.ttf",
        width_scale=1.0,
        pressure=0.45,
        wobble_amp=10.0,
        rough=4.0,
        slant=0.025,
        angle_deg=2.0,
        scale_var=0.04,
        shift=9.0,
        description="Balanced hand-drawn math symbols.",
    ),
    Style(
        family="Handwrite Math Slanted",
        style_name="Regular",
        file_name="HandwriteMath-Slanted.ttf",
        width_scale=0.95,
        pressure=0.52,
        wobble_amp=13.0,
        rough=4.5,
        slant=0.075,
        angle_deg=3.2,
        scale_var=0.05,
        shift=12.0,
        italic_angle=-8.0,
        description="More cursive, slanted hand-drawn math symbols.",
    ),
    Style(
        family="Handwrite Math Bold",
        style_name="Bold",
        file_name="HandwriteMath-Bold.ttf",
        width_scale=1.28,
        pressure=0.34,
        wobble_amp=8.0,
        rough=3.5,
        slant=0.02,
        angle_deg=1.5,
        scale_var=0.03,
        shift=7.0,
        weight=700,
        description="Heavier hand-drawn math symbols.",
    ),
    Style(
        family="Handwrite Math Neat",
        style_name="Regular",
        file_name="HandwriteMath-Neat.ttf",
        width_scale=0.92,
        pressure=0.30,
        wobble_amp=5.0,
        rough=2.2,
        slant=0.01,
        angle_deg=0.8,
        scale_var=0.02,
        shift=4.0,
        description="Neat, controlled hand-drawn math symbols.",
    ),
    Style(
        family="Handwrite Math Casual",
        style_name="Regular",
        file_name="HandwriteMath-Casual.ttf",
        width_scale=1.05,
        pressure=0.55,
        wobble_amp=16.0,
        rough=6.0,
        slant=0.05,
        angle_deg=4.0,
        scale_var=0.06,
        shift=14.0,
        description="Loose, casual hand-drawn math symbols.",
    ),
]


def dedupe(points):
    out = []
    for p in points:
        q = (int(round(p[0])), int(round(p[1])))
        if not out or q != out[-1]:
            out.append(q)
    return out


def make_glyph(contours):
    pen = TTGlyphPen(None)
    wrote = False
    for contour in contours:
        pts = dedupe(contour)
        if len(pts) < 3:
            continue
        pen.moveTo(pts[0])
        for p in pts[1:]:
            pen.lineTo(p)
        pen.closePath()
        wrote = True
    if not wrote:
        pen.moveTo((0, 0))
        pen.closePath()
    return pen.glyph()


def bounds(contours):
    xs = [p[0] for c in contours for p in c]
    ys = [p[1] for c in contours for p in c]
    if not xs:
        return 0, 0, 0, 0
    return min(xs), min(ys), max(xs), max(ys)


def build_font(style: Style, out_dir: pathlib.Path) -> pathlib.Path:
    set_style(style)
    symbols = glyphs()
    names = [".notdef", "space"] + [g.name for g in symbols]
    cmap = {g.codepoint: g.name for g in symbols}

    glyph_dict = {}
    metrics = {}
    for name, width in ((".notdef", 600), ("space", 500)):
        glyph_dict[name] = make_glyph([])
        metrics[name] = (width, 0)

    for g in symbols:
        styled = style_contours(
            g.contours,
            zlib.crc32(g.name.encode("utf-8")),
            angle_deg=style.angle_deg,
            scale=style.scale_var,
            shift=style.shift,
            slant=style.slant,
        )
        contours = [dedupe(c) for c in styled if len(dedupe(c)) >= 3]
        glyph_dict[g.name] = make_glyph(contours)
        xmin, _, _, _ = bounds(contours)
        advance = int(round(g.width * (0.1 + 0.9 * style.width_scale)))
        metrics[g.name] = (advance, max(0, xmin))

    ps_name = f"HandwriteMath-{style.style_name.replace(' ', '')}"
    fb = FontBuilder(UPEM, isTTF=True)
    fb.setupGlyphOrder(names)
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(glyph_dict)
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=ASCENT, descent=DESCENT, lineGap=0)
    fb.setupNameTable(
        {
            "copyright": "Copyright 2026 Handwriting-sim-rs contributors",
            "familyName": style.family,
            "styleName": style.style_name,
            "uniqueFontIdentifier": f"{ps_name}-{VERSION}",
            "fullName": f"{style.family} {style.style_name}",
            "version": f"Version {VERSION}",
            "psName": ps_name,
            "trademark": "Handwrite Math",
            "manufacturer": "Handwriting-sim-rs",
            "designer": "Handwriting-sim-rs contributors",
            "description": style.description or "Hand-drawn mathematical symbols.",
            "vendorURL": "https://github.com/bamboostrip/Handwriting-sim-rs",
            "licenseDescription": "SIL Open Font License, Version 1.1",
            "licenseInfoURL": "https://scripts.sil.org/OFL",
        }
    )
    fb.setupOS2(
        sTypoAscender=ASCENT,
        sTypoDescender=DESCENT,
        sTypoLineGap=0,
        usWinAscent=ASCENT,
        usWinDescent=WIN_DESCENT,
        sxHeight=500,
        sCapHeight=700,
        usWeightClass=style.weight,
        usWidthClass=5,
        fsType=0,
        achVendID="HWMS",
        fsSelection=0x0020 if style.weight >= 700 else 0x0040,
    )
    fb.setupPost(
        italicAngle=style.italic_angle,
        underlinePosition=-110,
        underlineThickness=50,
        isFixedPitch=0,
        keepGlyphNames=True,
    )
    fb.setupMaxp()
    fb.setupDummyDSIG()
    if style.weight >= 700:
        fb.font["head"].macStyle |= 0x0001
    if style.italic_angle != 0.0:
        fb.font["head"].macStyle |= 0x0002
    out_path = out_dir / style.file_name
    fb.save(out_path)
    print(f"wrote {out_path.name} ({out_path.stat().st_size} bytes, {len(symbols)} symbols)")
    return out_path


def main() -> int:
    out_dir = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT.parent / "crates" / "core" / "assets" / "fonts"
    out_dir.mkdir(parents=True, exist_ok=True)
    for style in STYLES:
        build_font(style, out_dir)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
