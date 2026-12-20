"""Rebuild NotoEmoji-Regular.ttf, the emoji font every OpenRig app bundles (openrig_core::fonts).

egui's own bundled Noto Emoji is the 2015 v1.05 cut (887 glyphs) and has never been updated, so
newer emoji in supporters' shout-outs (🤟 U+1F91F, 🫶, 🥹 ...) drew as tofu boxes. This takes
Google's current monochrome Noto Emoji and trims it for egui.

Source: https://github.com/google/fonts/raw/main/ofl/notoemoji/NotoEmoji%5Bwght%5D.ttf
        (v3.002, sha256 de6c18832938afc99caf132b39d6a30a19bac7f2e812e28db2535b4608d27551)
Licence: SIL Open Font License 1.1, see OFL-NotoEmoji.txt (also kept in the font's name table).

Trim: fixed at Regular weight (egui has no variable-font axes); ASCII and private-use codepoints
dropped (ASCII always comes from Ubuntu/Hack); layout tables dropped (egui does no shaping, so the
ZWJ, flag and skin-tone ligatures would never be used); hinting dropped. ZWJ and the variation
selectors stay, as zero-width glyphs, so "❤️" and joined sequences show no stray boxes; skin-tone
modifiers become zero-width too (see below).

    pip install fonttools
Writes two fonts next to each other:
- NotoEmoji-Regular.ttf: the emoji. openrig_core::fonts puts it last in every font family, so it
  only draws what no other font has and existing icons keep their look.
- NotoEmoji-Marks.ttf: only the invisible characters (ZWJ, variation selectors, skin tones, tags),
  put right after the text font, so an OS symbol font that draws them visibly (Windows' Segoe UI
  Symbol has skin-tone squares) never gets the chance.

    pip install fonttools
    python make_emoji_font.py "NotoEmoji[wght].ttf" NotoEmoji-Regular.ttf
"""
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

src, out = sys.argv[1], sys.argv[2]
marks_out = out.replace("-Regular.ttf", "-Marks.ttf")
MARKS = [0x200D, *range(0xFE00, 0xFE10), *range(0x1F3FB, 0x1F400), *range(0xE0020, 0xE0080)]


def trim(font, unicodes, path, notdef_outline):
    opts = subset.Options()
    opts.layout_features = []
    opts.hinting = False
    opts.name_IDs = ["*"]  # keep the copyright and OFL licence fields
    opts.name_languages = ["*"]
    opts.notdef_outline = notdef_outline
    opts.drop_tables += ["GSUB", "GPOS", "GDEF", "STAT"]
    s = subset.Subsetter(opts)
    s.populate(unicodes=unicodes)
    s.subset(font)
    font.save(path)
    print(f"{path}: {len(unicodes)} codepoints")


f = instancer.instantiateVariableFont(TTFont(src), {"wght": 400}, updateFontNames=False)
# Skin-tone modifiers (U+1F3FB-1F3FF) draw as shaded squares that look exactly like tofu once they
# can't fuse with the hand before them: map them to the empty zero-width ZWJ glyph, so 👍🏽 shows
# as a plain 👍 (a one-colour font can't show the tone anyway).
for table in f["cmap"].tables:
    if table.isUnicode():
        for cp in range(0x1F3FB, 0x1F400):
            if cp in table.cmap:
                table.cmap[cp] = table.cmap[0x200D]
cmap = f.getBestCmap()
keep = sorted(c for c in cmap if c > 0x7F and not (0xE000 <= c <= 0xF8FF or c >= 0xF0000))
trim(f, keep, out, notdef_outline=True)

marks = TTFont(out)
cmap = marks.getBestCmap()
hmtx = marks["hmtx"]
kept = [c for c in MARKS if c in cmap]
assert all(hmtx[cmap[c]][0] == 0 for c in kept), "a mark glyph has width"
trim(marks, kept, marks_out, notdef_outline=False)
