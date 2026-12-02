# Handwrite Math Symbols

项目内置 5 套手写数学符号字体，用于用户手写字体缺少数学符号时的兜底。

- 字形数：每套 49 个数学特殊符号（∑、∫、√、∞、关系符、箭头、集合/逻辑符、希腊字母等）
- 许可：SIL Open Font License 1.1（见同目录 `OFL.txt`）
- 生成脚本：`scripts/generate_handwrite_math_font.py`
- 预览脚本：`scripts/preview_handwrite_math_font.py`
- 依赖：`pip install fonttools`

## 内置风格

| 文件 | 家族 | 特点 |
|---|---|---|
| `HandwriteMath-Regular.ttf` | Handwrite Math | 均衡 |
| `HandwriteMath-Slanted.ttf` | Handwrite Math Slanted | 更连笔、更倾斜 |
| `HandwriteMath-Bold.ttf` | Handwrite Math Bold | 更粗、更重 |
| `HandwriteMath-Neat.ttf` | Handwrite Math Neat | 更工整、边缘更干净 |
| `HandwriteMath-Casual.ttf` | Handwrite Math Casual | 更随意、更潦草 |

应用内可在「排版 → 数学公式 → 符号风格」切换；兜底顺序为：用户字体 → 所选手写符号风格 → KaTeX。

## 重新生成

```bash
python3 -m venv /tmp/handwrite-font-venv
/tmp/handwrite-font-venv/bin/pip install fonttools
/tmp/handwrite-font-venv/bin/python scripts/generate_handwrite_math_font.py
```

## 预览

```bash
/tmp/handwrite-font-venv/bin/python scripts/preview_handwrite_math_font.py
# 默认输出 /tmp/latex-math-samples/font_preview.html
```

预览页用 SVG 轮廓展示 5 套字体的全部字形，不受字体缓存影响。

## 使用方式

- 应用内自动使用：用户字体缺字 → 所选内置手写符号字体 → KaTeX。
- 也可单独安装某个 TTF，在支持 Unicode 数学符号的软件中作为符号字体使用；它不包含正文、中文或拉丁字母。
