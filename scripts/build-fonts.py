"""Pins Noto Sans and Noto Sans Mono to normal width, keeps weights 300-700, trims them to Latin,
Greek and Cyrillic, and renames the family so it never collides with an
installed Noto Sans. The copyright and license stay in the font's name table.

Run it from the repository root. The sources are the variable fonts in google/fonts, under ofl/notosans:

    uv run --with fonttools python scripts/build-fonts.py \
        'NotoSans[wdth,wght].ttf' core/assets/fonts/ZenosyneSans.ttf \
        'NotoSans-Italic[wdth,wght].ttf' core/assets/fonts/ZenosyneSans-Italic.ttf

The monospace source is ofl/notosansmono/NotoSansMono[wdth,wght].ttf:

    uv run --with fonttools python scripts/build-fonts.py --mono \
        'NotoSansMono[wdth,wght].ttf' core/assets/fonts/ZenosyneSansMono.ttf
"""
import shutil
import sys
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from fontTools import subset

FAMILY = "Zenosyne Sans"
UNICODES = (
    "U+0000-024F,U+0259,U+02B0-02FF,U+0300-036F,U+0370-03FF,U+0400-045F,"
    "U+0490-0491,U+1E00-1EFF,U+2000-206F,U+2070-209F,U+20A0-20CF,U+2100-2122,"
    "U+2190-2199,U+2212,U+2215,U+2248,U+2260,U+2264-2265,U+FB01-FB02,U+FEFF,U+FFFD"
)

def build(source, target, italic, mono=False):
    family = "Zenosyne Sans Mono" if mono else FAMILY
    postscript = "ZenosyneSansMono" if mono else "ZenosyneSans"
    original = "NotoSansMono" if mono else "NotoSans"
    font = TTFont(source)
    font = instancer.instantiateVariableFont(font, {"wdth": 100, "wght": (300, 700)})
    font.save(target)
    font = TTFont(target)
    options = subset.Options()
    options.layout_features = options.layout_features + ["tnum", "lnum", "pnum", "case"]
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.glyph_names = False
    options.hinting = False
    sub = subset.Subsetter(options)
    sub.populate(unicodes=subset.parse_unicodes(UNICODES))
    sub.subset(font)
    style = "Italic" if italic else "Regular"
    names = font["name"]
    for record in list(names.names):
        if record.nameID in (1, 16):
            names.setName(family, record.nameID, record.platformID, record.platEncID, record.langID)
        elif record.nameID == 4:
            names.setName(f"{family} {style}".replace(" Regular", ""), 4, record.platformID, record.platEncID, record.langID)
        elif record.nameID == 6:
            names.setName(f"{postscript}-{style}", 6, record.platformID, record.platEncID, record.langID)
        elif record.nameID == 3:
            names.setName(f"{family} {style}; derived from {'Noto Sans Mono' if mono else 'Noto Sans'}", 3, record.platformID, record.platEncID, record.langID)
        elif record.nameID == 25:
            names.setName(postscript + ("Italic" if italic else ""), 25, record.platformID, record.platEncID, record.langID)
    # Named instances keep their own subfamily names, which still read "Noto".
    if "fvar" in font:
        for instance in font["fvar"].instances:
            if instance.postscriptNameID not in (0xFFFF, None):
                old = names.getDebugName(instance.postscriptNameID) or ""
                for record in names.names:
                    if record.nameID == instance.postscriptNameID:
                        names.setName(old.replace(original, postscript), record.nameID, record.platformID, record.platEncID, record.langID)
    font.save(target)

if sys.argv[1] == "--mono":
    build(sys.argv[2], sys.argv[3], False, mono=True)
    shutil.copyfile(sys.argv[3], "webextension/fonts/ZenosyneSansMono.ttf")
else:
    build(sys.argv[1], sys.argv[2], False)
    build(sys.argv[3], sys.argv[4], True)
    # The browser extension loads its files from its own directory.
    shutil.copyfile(sys.argv[2], "webextension/fonts/ZenosyneSans.ttf")
