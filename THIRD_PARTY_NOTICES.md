# Third-Party Notices

本项目的 LaTeX 数学公式排版使用以下第三方组件。

## RaTeX

- 项目：https://github.com/erweixin/RaTeX
- 版本：`ratex-parser` / `ratex-layout` / `ratex-types` / `ratex-font` / `ratex-katex-fonts` `0.1.16`
- 许可：MIT License
- 用途：LaTeX 解析、数学排版与 DisplayList 输出

RaTeX 的 MIT 许可全文见其仓库 `LICENSE` 文件。

## KaTeX 字体

- 来源：https://github.com/KaTeX/KaTeX
- 文件：`KaTeX_*.ttf`（随 `ratex-katex-fonts` 分发）
- 许可：SIL Open Font License, Version 1.1（OFL-1.1）
- 用途：公式数学符号、大型定界符、花体等字形

OFL 1.1 全文见 `ratex-katex-fonts` crate 的 `fonts/OFL.txt`，字体来源说明见 `fonts/FONT_NOTICE.txt`。

> KaTeX 软件本身使用 MIT 许可；字体二进制按 OFL 1.1 分发。

## Handwrite Math Symbols

- 文件：`crates/core/assets/fonts/HandwriteMath-*.ttf`（Regular / Slanted / Bold / Neat / Casual）
- 生成脚本：`scripts/generate_handwrite_math_font.py`
- 许可：SIL Open Font License, Version 1.1（OFL-1.1）
- 用途：用户手写字体缺少数学特殊符号时，作为内置手写符号兜底

OFL 1.1 全文见 `crates/core/assets/fonts/OFL.txt`。这些字体由本项目脚本程序化生成，不含第三方字体轮廓。
