"""Tests for tools/slice.py — spec 6.2 slicing semantics.

Run with the pinned interpreter:
  C:/Users/flw/AppData/Local/Python/pythoncore-3.14-64/python.exe -m pytest tools/ -q
"""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent

CJK_START = 0x2E80  # must mirror slice.py: only CJK codepoints get sliced
ASCII_LO, ASCII_HI = 0x20, 0x7E  # must mirror slice.py: common-0 preloads family ASCII
# OS/2 ulCodePageRange1 bits for CP932 / CP936 / CP949 / CP950 — the Word/WPS
# CJK line-height trigger (rword crates/layout/src/cjk_line_height.rs)
CJK_CODE_PAGE_BITS = (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20)


def run_slice(inp: str, key: str, extra: list[str] = []) -> tuple[Path, dict]:
    """Run slice.py into a fresh temp dir; return (out_dir, parsed manifest)."""
    out = tempfile.mkdtemp()
    subprocess.run(
        [sys.executable, str(REPO / "tools/slice.py"), "--input", inp,
         "--key", key, "--out", out, "--block-size", "64", *extra],
        check=True,
    )
    manifest = json.loads((Path(out) / "manifest.json").read_text(encoding="utf-8"))
    return Path(out), manifest


def assert_woff2_magic(path: Path) -> None:
    # Regression guard for the Task 5 lesson: TTFont.save() only applies the
    # woff2 flavor when font.flavor is set on the font object — the manifest's
    # format field alone would stay green while the bytes stay TTF/OTF.
    assert path.read_bytes()[:4] == b"wOF2", f"not woff2 bytes: {path}"


def test_small_font_slices():
    # NotoSans is the Latin family: ships whole (no slices), converted to woff2.
    out, m = run_slice(str(REPO / "sources/NotoSans-Regular.ttf"), "notosans",
                       ["--is-latin"])
    fam = m["families"]["notosans"]
    assert fam["displayName"]
    assert fam["whole"]["format"] == "woff2"
    assert fam["whole"]["bytes"] > 0
    assert "slices" not in fam and "full" not in fam
    assert_woff2_magic(out / "notosans" / "regular.woff2")


def test_cjk_layout_common_then_blocks():
    out, m = run_slice(
        str(REPO / "sources/NotoSansCJKsc-Regular.otf"), "notosanscjksc",
        ["--freq", str(REPO / "tools/freq/junda.txt"),
         "--common-count", "2", "--common-per-slice", "500",
         "--block-size", "2048"],
    )
    fam = m["families"]["notosanscjksc"]
    commons = [s for s in fam["slices"] if s["kind"] == "common"]
    blocks = [s for s in fam["slices"] if s["kind"] == "block"]
    assert len(commons) == 2 and commons[0]["preload"] is True
    assert len(blocks) >= 10  # ~29k CJK codepoints / 2048 per block
    # slice intervals must be disjoint across all slices
    seen = set()
    for s in fam["slices"]:
        for lo, hi in s["codepoints"]:
            assert lo <= hi
            assert not any(c in seen for c in range(lo, hi + 1))
            seen.update(range(lo, hi + 1))
    # slices cover the CJK region of the source cmap plus common-0's preloaded
    # family ASCII — the remaining Latin still ships only via the whole Latin
    # family / the family's own `full` fallback
    from fontTools.ttLib import TTFont
    src = TTFont(REPO / "sources/NotoSansCJKsc-Regular.otf")
    src_cps = set(src.getBestCmap().keys())
    assert seen == ({cp for cp in src_cps if cp >= CJK_START}
                    | {cp for cp in src_cps if ASCII_LO <= cp <= ASCII_HI})
    # every artifact class (common, block, full) is genuinely woff2 bytes
    assert_woff2_magic(out / commons[0]["url"])
    assert_woff2_magic(out / blocks[0]["url"])
    assert_woff2_magic(out / fam["full"]["url"])
    # every slice is the same FACE as the source: OS/2 code-page ownership is
    # a property of the font, not of the subset (see test_slices_keep_cjk_code_page_bits)
    from fontTools.ttLib import TTFont as _TT
    src_cp = src["OS/2"].ulCodePageRange1
    for s in fam["slices"] + [fam["full"]]:
        got = _TT(out / s["url"])["OS/2"].ulCodePageRange1
        assert got == src_cp, f"{s['url']}: ulCodePageRange1 0x{got:08x} != source 0x{src_cp:08x}"


def test_common0_preloads_family_ascii(tmp_path):
    # "bold digits" regression (2026-10-18): a run whose resolved font slots
    # all name a CJK family shapes its ASCII digits from the global fallback
    # chain when the family's slices carry no ASCII — visually a different
    # (heavier) glyph set. common-0, the preload slice, must carry the
    # family's own cmap-present ASCII, and no other slice may.
    from _testutil import make_tiny_cjk_font
    tiny = make_tiny_cjk_font(tmp_path / "notosanscjksc-tiny.otf")
    out, m = run_slice(
        str(tiny), "notosanscjksc",
        ["--freq", str(REPO / "tools/freq/junda.txt"),
         "--common-count", "2", "--common-per-slice", "200",
         "--block-size", "100"],
    )
    fam = m["families"]["notosanscjksc"]
    common0 = next(s for s in fam["slices"] if s["id"] == "common-0")
    assert common0["preload"] is True
    cps0 = {cp for lo, hi in common0["codepoints"] for cp in range(lo, hi + 1)}
    for ch in "0123456789":
        assert ord(ch) in cps0, f"digit {ch!r} missing from common-0"
    from fontTools.ttLib import TTFont
    src_ascii = {cp for cp in TTFont(tiny).getBestCmap()
                 if ASCII_LO <= cp <= ASCII_HI}
    assert src_ascii, "test font unexpectedly lacks ASCII"
    assert src_ascii <= cps0, "common-0 must preload the family's full ASCII"
    for s in fam["slices"]:
        if s["id"] != "common-0":
            for lo, _hi in s["codepoints"]:
                assert lo >= CJK_START, "ASCII leaked outside common-0"
    assert_woff2_magic(out / common0["url"])


def test_slices_keep_cjk_code_page_bits(tmp_path):
    # Word/WPS lay out a font whose OS/2 ulCodePageRange1 advertises a CJK
    # code page (bits 17-20) on its Windows box x 1.3 (rword
    # cjk_line_height.rs). fontTools prunes those bits per subset from the
    # retained cmap, so every slice that happens not to carry the code page's
    # probe characters lost them — all common-*/blk-* slices came out at
    # 0x1 and rword fell back to the hhea box: 14 % shorter lines in the
    # browser than in the native hosts using the same fonts whole.
    from fontTools.ttLib import TTFont
    from fontTools import subset as ft_subset

    src_path = REPO / "sources/NotoSansCJKsc-Regular.otf"
    # Make a source that DOES carry the CJK bits: the tiny helper pre-subsets
    # with default options (which prune), so stamp the real source's ranges
    # onto the tiny font first — exactly the state a commercial CJK font
    # (SimSun & co: 0x40001) is in.
    from _testutil import make_tiny_cjk_font
    tiny = make_tiny_cjk_font(tmp_path / "cjk-with-bits.otf")
    real_ranges = TTFont(src_path)["OS/2"]
    tiny_font = TTFont(tiny)
    assert real_ranges.ulCodePageRange1 & CJK_CODE_PAGE_BITS, "fixture: source has CJK bits"
    tiny_font["OS/2"].ulCodePageRange1 = real_ranges.ulCodePageRange1
    tiny_font["OS/2"].ulCodePageRange2 = real_ranges.ulCodePageRange2
    tiny_font.save(tiny)
    assert TTFont(tiny)["OS/2"].ulCodePageRange1 & CJK_CODE_PAGE_BITS

    # Control: fontTools' default pruning drops the bits on a plain subset.
    opts = ft_subset.Options()
    plain = ft_subset.load_font(str(tiny), opts)
    ss = ft_subset.Subsetter(opts)
    ss.populate(text="的一是了我不在人有他这")
    ss.subset(plain)
    assert not (plain["OS/2"].ulCodePageRange1 & CJK_CODE_PAGE_BITS), \
        "fixture: fontTools is expected to prune the CJK bits by default"

    out, m = run_slice(
        str(tiny), "cjkbits",
        ["--freq", str(REPO / "tools/freq/junda.txt"),
         "--common-count", "2", "--common-per-slice", "50",
         "--block-size", "50"],
    )
    fam = m["families"]["cjkbits"]
    assert fam["slices"] and fam["full"]
    for s in fam["slices"] + [fam["full"]]:
        os2 = TTFont(out / s["url"])["OS/2"]
        assert os2.ulCodePageRange1 & CJK_CODE_PAGE_BITS, \
            f"{s['url']}: CJK code-page bits pruned (0x{os2.ulCodePageRange1:08x})"
        assert os2.ulCodePageRange1 == real_ranges.ulCodePageRange1, s["url"]
        assert os2.ulCodePageRange2 == real_ranges.ulCodePageRange2, s["url"]


def test_latin_whole_keeps_its_code_page_bits(tmp_path):
    # A Latin family shipped whole must not gain CJK bits either: ranges are
    # copied, never computed.
    from fontTools.ttLib import TTFont
    out, m = run_slice(str(REPO / "sources/NotoSans-Regular.ttf"), "notosans",
                       ["--is-latin"])
    got = TTFont(out / "notosans" / "regular.woff2")["OS/2"].ulCodePageRange1
    src = TTFont(REPO / "sources/NotoSans-Regular.ttf")["OS/2"].ulCodePageRange1
    assert got == src
    assert not (got & CJK_CODE_PAGE_BITS)
