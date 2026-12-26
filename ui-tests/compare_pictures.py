"""Tells how much two pictures differ and marks where: compare_pictures.py EXPECTED ACTUAL DIFFERENCE"""

import sys

from PIL import Image
from pixelmatch.contrib.PIL import pixelmatch


def main(expected_file, actual_file, difference_file):
    expected, actual = (Image.open(file).convert("RGBA") for file in (expected_file, actual_file))
    if expected.size != actual.size:
        print(f"The pictures have different sizes: {expected.size} and {actual.size}", file=sys.stderr)
        return 2
    marked = Image.new("RGBA", actual.size)
    changed = pixelmatch(expected, actual, marked, threshold=0.1)
    if not changed:
        print("The pictures are the same")
        return 0
    marked.save(difference_file)
    share = changed * 100 / (actual.width * actual.height)
    print(f"{share:.3f}% differs, {changed} pixels. Marked in red: {difference_file}")
    return 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
