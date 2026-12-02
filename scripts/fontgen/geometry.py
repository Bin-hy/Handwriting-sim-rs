"""笔画几何工具：采样、扰动、胶囊轮廓、填充多边形。"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass

Point = tuple[float, float]


@dataclass
class Style:
    """一套字体的手写风格参数。"""

    family: str
    style_name: str
    file_name: str
    width_scale: float = 1.0
    pressure: float = 0.45
    wobble_amp: float = 10.0
    rough: float = 4.0
    slant: float = 0.025
    angle_deg: float = 2.0
    scale_var: float = 0.04
    shift: float = 9.0
    weight: int = 400
    italic_angle: float = 0.0
    description: str = ""


DEFAULT_STYLE = Style(
    family="Handwrite Math",
    style_name="Regular",
    file_name="HandwriteMath-Regular.ttf",
)
STYLE: Style = DEFAULT_STYLE


def set_style(style: Style) -> None:
    global STYLE
    STYLE = style



def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def sample_line(p0: Point, p1: Point, n: int = 14) -> list[Point]:
    return [(lerp(p0[0], p1[0], i / n), lerp(p0[1], p1[1], i / n)) for i in range(n + 1)]


def sample_cubic(p0: Point, c1: Point, c2: Point, p3: Point, n: int = 32) -> list[Point]:
    out = []
    for i in range(n + 1):
        t = i / n
        mt = 1 - t
        x = mt**3 * p0[0] + 3 * mt**2 * t * c1[0] + 3 * mt * t**2 * c2[0] + t**3 * p3[0]
        y = mt**3 * p0[1] + 3 * mt**2 * t * c1[1] + 3 * mt * t**2 * c2[1] + t**3 * p3[1]
        out.append((x, y))
    return out


def sample_quad(p0: Point, c1: Point, p2: Point, n: int = 24) -> list[Point]:
    out = []
    for i in range(n + 1):
        t = i / n
        mt = 1 - t
        x = mt**2 * p0[0] + 2 * mt * t * c1[0] + t**2 * p2[0]
        y = mt**2 * p0[1] + 2 * mt * t * c1[1] + t**2 * p2[1]
        out.append((x, y))
    return out


def sample_arc(cx: float, cy: float, rx: float, ry: float, a0_deg: float, a1_deg: float, n: int = 40) -> list[Point]:
    out = []
    for i in range(n + 1):
        a = math.radians(lerp(a0_deg, a1_deg, i / n))
        out.append((cx + rx * math.cos(a), cy + ry * math.sin(a)))
    return out


def sample_ellipse(cx: float, cy: float, rx: float, ry: float, n: int = 48) -> list[Point]:
    pts = sample_arc(cx, cy, rx, ry, 0, 360, n)
    pts[-1] = pts[0]
    return pts


def _normals(points: list[Point]) -> list[Point]:
    out = []
    n = len(points)
    for i, _ in enumerate(points):
        a = points[max(0, i - 1)]
        b = points[min(n - 1, i + 1)]
        dx, dy = b[0] - a[0], b[1] - a[1]
        length = math.hypot(dx, dy) or 1.0
        out.append((-dy / length, dx / length))
    return out


def wobble(points: list[Point], seed: int, amp: float, closed: bool = False) -> list[Point]:
    """平滑扰动中心线。闭合曲线用整周期正弦，保证首尾一致。"""
    if amp <= 0 or len(points) < 3:
        return points
    rnd = random.Random(seed)
    phase = rnd.uniform(0, math.tau)
    normals = _normals(points)
    out = []
    n = len(points) - 1
    for i, (p, nrm) in enumerate(zip(points, normals)):
        t = i / max(n, 1)
        if closed:
            off = amp * (0.65 * math.sin(math.tau * t + phase) + 0.35 * math.sin(2.3 * math.tau * t + phase * 0.7))
        else:
            fade = math.sin(math.pi * t) ** 0.5
            off = amp * fade * (0.6 * math.sin(3.1 * t + phase) + 0.4 * math.sin(7.3 * t + phase * 0.5))
        out.append((p[0] + nrm[0] * off, p[1] + nrm[1] * off))
    if closed:
        out[-1] = out[0]
    return out


def signed_area(points: list[Point]) -> float:
    area = 0.0
    for (x0, y0), (x1, y1) in zip(points, points[1:] + points[:1]):
        area += x0 * y1 - x1 * y0
    return area / 2.0


def ensure_ccw(points: list[Point]) -> list[Point]:
    return points if signed_area(points) >= 0 else list(reversed(points))


def capsule(a: Point, b: Point, ra: float, rb: float, cap_segments: int = 6) -> list[Point]:
    dx, dy = b[0] - a[0], b[1] - a[1]
    length = math.hypot(dx, dy)
    if length < 1e-6:
        return ensure_ccw(sample_arc(a[0], a[1], ra, ra, 0, 360, cap_segments * 4))
    nx, ny = -dy / length, dx / length
    left_a = (a[0] + nx * ra, a[1] + ny * ra)
    right_a = (a[0] - nx * ra, a[1] - ny * ra)
    left_b = (b[0] + nx * rb, b[1] + ny * rb)
    right_b = (b[0] - nx * rb, b[1] - ny * rb)

    pts = [left_a, left_b]
    angle = math.atan2(ny, nx)
    # 终点圆帽：从左法线经前进方向转到右法线
    for k in range(1, cap_segments + 1):
        ang = angle - math.pi * k / cap_segments
        pts.append((b[0] + rb * math.cos(ang), b[1] + rb * math.sin(ang)))
    pts.append(right_b)
    pts.append(right_a)
    # 起点圆帽：从右法线经后退方向转到左法线
    for k in range(1, cap_segments + 1):
        ang = angle - math.pi - math.pi * k / cap_segments
        pts.append((a[0] + ra * math.cos(ang), a[1] + ra * math.sin(ang)))
    return ensure_ccw(pts)


def roughen_contour(points: list[Point], seed: int, amp: float = 1.6) -> list[Point]:
    """轻微扰动轮廓边缘，模拟笔尖/墨水的不规则边。"""
    if amp <= 0 or len(points) < 3:
        return points
    rnd = random.Random(seed ^ 0x9E37)
    phase = rnd.uniform(0, math.tau)
    out = []
    for i, (x, y) in enumerate(points):
        t = i / len(points)
        off = amp * (0.6 * math.sin(11.0 * t + phase) + 0.4 * math.sin(29.0 * t + phase * 1.7))
        out.append((x + off, y - off * 0.65))
    return out


def stroke(
    points: list[Point],
    width0: float,
    width1: float,
    seed: int = 0,
    wobble_amp: float | None = None,
    pressure: float | None = None,
    rough: float | None = None,
) -> list[list[Point]]:
    if len(points) < 2:
        return []
    wobble_amp = STYLE.wobble_amp if wobble_amp is None else wobble_amp
    pressure = STYLE.pressure if pressure is None else pressure
    rough = STYLE.rough if rough is None else rough
    width0 *= STYLE.width_scale
    width1 *= STYLE.width_scale
    pts = wobble(points, seed, wobble_amp)
    rnd = random.Random(seed ^ 0x5A5A)
    phase = rnd.uniform(0, math.tau)
    phase2 = rnd.uniform(0, math.tau)
    widths = []
    for i in range(len(pts)):
        t = i / (len(pts) - 1)
        base = lerp(width0, width1, t)
        # 两端收笔更细，中段有笔压；再叠一层低频粗细起伏
        swell = (1.0 - pressure) + pressure * (math.sin(math.pi * t) ** 0.55)
        noise = 1.0 + 0.13 * math.sin(math.tau * 1.3 * t + phase) + 0.07 * math.sin(math.tau * 3.7 * t + phase2)
        widths.append(base * swell * noise)
    contours = []
    for i in range(len(pts) - 1):
        cap = capsule(pts[i], pts[i + 1], widths[i] / 2, widths[i + 1] / 2)
        contours.append(roughen_contour(cap, seed * 131 + i, rough))
    return contours


def style_contours(
    contours: list[list[Point]],
    seed: int,
    angle_deg: float = 2.0,
    scale: float = 0.04,
    shift: float = 9.0,
    slant: float = 0.025,
) -> list[list[Point]]:
    """每个字形轻微旋转/缩放/平移/倾斜，避免所有符号共用同一几何网格。"""
    rnd = random.Random(seed ^ 0xC0FFEE)
    angle = math.radians(rnd.uniform(-angle_deg, angle_deg))
    sx = 1.0 + rnd.uniform(-scale, scale)
    sy = 1.0 + rnd.uniform(-scale, scale)
    dx = rnd.uniform(-shift, shift)
    dy = rnd.uniform(-shift, shift)
    cos_a, sin_a = math.cos(angle), math.sin(angle)
    all_pts = [p for c in contours for p in c]
    if not all_pts:
        return contours
    cx = sum(p[0] for p in all_pts) / len(all_pts)
    cy = sum(p[1] for p in all_pts) / len(all_pts)
    out = []
    for c in contours:
        nc = []
        for x, y in c:
            x, y = x - cx, y - cy
            x, y = x * sx, y * sy
            x, y = x * cos_a - y * sin_a, x * sin_a + y * cos_a
            x, y = x + (y + 300.0) * slant, y
            nc.append((x + cx + dx, y + cy + dy))
        out.append(nc)
    return out


def hand_loop(cx: float, cy: float, rx: float, ry: float, start_deg: float = 105.0) -> list[Point]:
    """开放的手写环：起点与终点错开约 5°，避免完美闭合的几何椭圆。"""
    return sample_arc(cx, cy, rx, ry, start_deg, start_deg + 355, 46)


def polygon(points: list[Point], seed: int = 0, wobble_amp: float = 3.0) -> list[Point]:
    return ensure_ccw(roughen_contour(wobble(points, seed, wobble_amp, closed=True), seed, 1.1))


def circle(cx: float, cy: float, r: float, seed: int = 0) -> list[Point]:
    return polygon(sample_ellipse(cx, cy, r, r, 36), seed, 2.0)

