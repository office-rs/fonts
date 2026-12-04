"""Tests for tools/verify.py — spec 6.5 integrity gate.

Run with the pinned interpreter:
  C:/Users/flw/AppData/Local/Python/pythoncore-3.14-64/python.exe -m pytest tools/ -q
"""
import json, subprocess, sys, tempfile
from pathlib import Path
REPO = Path(__file__).resolve().parent.parent

def test_verify_passes_on_fresh_slice(tmp_path):
    out = tmp_path / "d"
    subprocess.run([sys.executable, str(REPO / "tools/slice.py"),
                    "--input", str(REPO / "sources/NotoSans-Regular.ttf"),
                    "--key", "notosans", "--is-latin", "--out", str(out)], check=True)
    r = subprocess.run([sys.executable, str(REPO / "tools/verify.py"), str(out / "manifest.json"),
                        "--sources", str(REPO / "sources")], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr

def test_verify_passes_on_fresh_cjk_slice(tmp_path):
    # Exercises the CJK coverage path of the gate: the slice union must equal
    # the source cmap's CJK region PLUS common-0's preloaded family ASCII.
    # Runs against a tiny pre-subset CJK source (fast); `--sources` points
    # at its dir so find_source matches notosanscjksc-tiny.otf.
    from _testutil import make_tiny_cjk_font
    tiny = make_tiny_cjk_font(tmp_path / "notosanscjksc-tiny.otf")
    out = tmp_path / "d"
    subprocess.run([sys.executable, str(REPO / "tools/slice.py"),
                    "--input", str(tiny),
                    "--key", "notosanscjksc", "--freq", str(REPO / "tools/freq/junda.txt"),
                    "--common-count", "2", "--common-per-slice", "200",
                    "--block-size", "100", "--out", str(out)], check=True)
    r = subprocess.run([sys.executable, str(REPO / "tools/verify.py"), str(out / "manifest.json"),
                        "--sources", str(tmp_path)], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr

def test_verify_catches_corrupt_sha(tmp_path):
    out = tmp_path / "d"
    subprocess.run([sys.executable, str(REPO / "tools/slice.py"),
                    "--input", str(REPO / "sources/NotoSans-Regular.ttf"),
                    "--key", "notosans", "--is-latin", "--out", str(out)], check=True)
    m = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    m["families"]["notosans"]["whole"]["sha256"] = "0" * 64
    (out / "manifest.json").write_text(json.dumps(m), encoding="utf-8")
    r = subprocess.run([sys.executable, str(REPO / "tools/verify.py"), str(out / "manifest.json")], capture_output=True, text=True)
    assert r.returncode != 0


def test_verify_catches_pruned_code_page_bits(tmp_path):
    # A slice whose OS/2 ulCodePageRange lost the source's CJK bits renders at
    # a different line height than its siblings (rword cjk_line_height.rs);
    # the gate must refuse such a tree. Produced by slicing with fontTools'
    # default pruning (what slice.py did before it carried the ranges over).
    from fontTools.ttLib import TTFont
    from _testutil import make_tiny_cjk_font
    tiny = make_tiny_cjk_font(tmp_path / "notosanscjksc-tiny.otf")
    real = TTFont(REPO / "sources/NotoSansCJKsc-Regular.otf")["OS/2"]
    font = TTFont(tiny)
    font["OS/2"].ulCodePageRange1 = real.ulCodePageRange1
    font["OS/2"].ulCodePageRange2 = real.ulCodePageRange2
    font.save(tiny)
    out = tmp_path / "d"
    subprocess.run([sys.executable, str(REPO / "tools/slice.py"),
                    "--input", str(tiny),
                    "--key", "notosanscjksc", "--freq", str(REPO / "tools/freq/junda.txt"),
                    "--common-count", "1", "--common-per-slice", "50",
                    "--block-size", "50", "--out", str(out)], check=True)
    args = [sys.executable, str(REPO / "tools/verify.py"), str(out / "manifest.json"),
            "--sources", str(tmp_path)]
    r = subprocess.run(args, capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    # Corrupt one slice's ranges the way the old slicer did.
    manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    slice_ref = manifest["families"]["notosanscjksc"]["slices"][0]
    path = out / slice_ref["url"]
    font = TTFont(path)
    font["OS/2"].ulCodePageRange1 = 0x1
    font["OS/2"].ulCodePageRange2 = 0
    font.save(str(path))
    import hashlib
    data = path.read_bytes()
    slice_ref["sha256"] = hashlib.sha256(data).hexdigest()
    slice_ref["bytes"] = len(data)
    (out / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    r = subprocess.run(args, capture_output=True, text=True)
    assert r.returncode != 0
    assert "code-page ranges" in r.stderr, r.stderr
