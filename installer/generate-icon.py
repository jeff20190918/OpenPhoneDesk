"""Generate the Windows icon matching app/static/brand-mark.svg."""
from pathlib import Path

from PIL import Image, ImageDraw

root = Path(__file__).resolve().parent.parent
image = Image.new("RGBA", (1024, 1024))
draw = ImageDraw.Draw(image)
scale = 16


def box(values):
    return tuple(int(v * scale) for v in values)


draw.rounded_rectangle(box((2, 2, 62, 62)), radius=15 * scale, fill="#15333a")
draw.rounded_rectangle(box((11, 13, 38, 51)), radius=8 * scale, fill="#74e0cc")
draw.rounded_rectangle(box((15, 17, 34, 47)), radius=4 * scale, fill="#15333a")
draw.line([box((20, 40)), box((29, 40))], fill="#74e0cc", width=3 * scale)
draw.line([box((42, 18)), box((49, 18)), box((53, 22)), box((53, 42)),
           box((49, 46)), box((42, 46))], fill="#c4e879", width=4 * scale, joint="curve")
image.save(root / "installer" / "app.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
image.resize((64, 64), Image.Resampling.LANCZOS).save(root / "app" / "static" / "favicon.ico", sizes=[(16, 16), (32, 32), (48, 48), (64, 64)])
