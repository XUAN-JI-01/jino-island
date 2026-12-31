"""Build the ordered Jino fallback subsets from original Noto CJK OTFs.

Run with Python + fonttools 4.69.1, passing the directory of original KR,
JP and HK assets. Source Han faces and HarmonyOS Sans stay unmodified.
Order must match src/theme/fonts.rs. Only remove a scalar when an earlier
face already supplies it across all weights, including offline installs.
"""
from pathlib import Path
from io import BytesIO
import argparse
from fontTools import subset
from fontTools.ttLib import TTFont

FONT_DIR = Path(__file__).resolve().parents[1] / "assets" / "fonts"


def build(source: Path, destination: Path):
    covered = set.intersection(*[
        set(TTFont(FONT_DIR / f"SourceHanSansCN-{weight}.otf").getBestCmap())
        for weight in ("Regular", "Medium", "Bold")
    ])
    destination.mkdir(parents=True, exist_ok=True)
    outputs = {}
    for region in ("KR", "JP", "HK"):
        path = source / f"NotoSans{region}-Regular.otf"
        font = TTFont(path, recalcTimestamp=False)
        if "Jino Fallback" in font["name"].getDebugName(1):
            raise ValueError("Supply the original Noto fonts, not a previous subset")
        chars = set(font.getBestCmap())
        keep = chars - covered
        opts = subset.Options()
        opts.name_IDs = ["*"]
        opts.name_languages = ["*"]
        opts.name_legacy = True
        opts.desubroutinize = True
        opts.recalc_timestamp = False
        reducer = subset.Subsetter(options=opts)
        reducer.populate(unicodes=keep)
        reducer.subset(font)
        family = f"Jino Fallback {region}"
        ps_name = family.replace(" ", "") + "-Regular"
        rename = {1: family, 3: ps_name, 4: family + " Regular", 6: ps_name, 16: family}
        for record in font["name"].names:
            if record.nameID in rename:
                record.string = rename[record.nameID].encode(record.getEncoding())
        if "CFF " in font:
            cff = font["CFF "].cff
            cff.fontNames[0] = ps_name
            top = cff.topDictIndex[0]
            top.FullName = family + " Regular"
            top.FamilyName = family
        data = BytesIO()
        font.save(data)
        result = TTFont(BytesIO(data.getvalue()))
        if set(result.getBestCmap()) != keep:
            raise ValueError(f"{region} fallback coverage changed")
        if not result["name"].getDebugName(13):
            raise ValueError("Font license must be retained")
        print(region, len(chars), "->", len(keep), "characters", path.stat().st_size, "->", data.tell(), "bytes")
        covered.update(keep)
        outputs[path.name] = data.getvalue()
    for name, data in outputs.items():
        (destination / name).write_bytes(data)
    print("Combined coverage", len(covered))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("originals", type=Path)
    parser.add_argument("--out", type=Path, default=FONT_DIR)
    args = parser.parse_args()
    build(args.originals, args.out)
