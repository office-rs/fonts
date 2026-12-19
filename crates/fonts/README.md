# office-rs-fonts

[← 返回 Rword](../../README.md)

Rword 的字体栈：基于 [Parley](https://github.com/linebender/parley) / fontique 的字体上下文与注册（整字体、切片、本地化别名、SansSerif 回退链）、字体加载、系统字体枚举、文本塑形，以及渲染消费的字形类型。架构层级第 1 层，与 `rword-dom` 平级——**不依赖任何 workspace crate**（dev-dependency 也不行）；`rword-layout` 在其上构建分页引擎，并 re-export 其全部公开 API。

## 职责

- 字体注册：整字体（含 `name` 表中的本地化家族别名）与按码位切分的字体切片（spec 2026-10-13 §8.2）
- 文本塑形：`TextShaper::shape_text` / `shape_text_with_styles`（按 run 的字号、粗斜体与字体族候选链）
- 系统字体枚举（原生）：`system_font_families()`；wasm 上为空
- 渲染消费的字形类型：`Glyph` / `GlyphFont` / `GlyphRun` / `PreeditLayout` / `LabelLayout`

## 模块

| 模块 | 内容 |
|---|---|
| `parley_font.rs` | `ParleyFontContext` 字体上下文（整字体 / 切片注册、别名、SansSerif 回退链） |
| `font_loader.rs` | `FontLoader` / `FontSpec` |
| `text_shaper.rs` | 文本塑形 |
| `system_fonts.rs` | 系统字体目录扫描（wasm 为空） |
| `font_strip_bitmaps.rs` | Vello 0.8 位图 strike 变通方案（升级 Vello 后需复测 `test_column.docx` 并考虑删除） |
| `glyph.rs` | `Glyph` / `GlyphFont` / `GlyphRun` / `PreeditLayout` / `LabelLayout` |

## 关键约定

- **`GlyphFont.data: Arc<Vec<u8>>`** —— 永远不要 `.clone()` 内部字节；CJK 字体单个 16–24 MB，逐片段拷贝会直接撑爆 wasm 内存。
- 需要驱动排版引擎（`ParleyLayoutEngine`）的字体测试放在 `rword-layout`（`crates/layout/src/parley_font_tests.rs`），不在本 crate。
- 字体分发通道、切片路由与回退链见 [`docs/agents/fonts.md`](../../docs/agents/fonts.md)。

## 测试

```bash
cargo test -p office-rs-fonts
```

## 许可证

Apache-2.0，详见 [LICENSE](../../LICENSE)。
