"""Build every logo asset AccessNow needs from the one transparent logo PNG.

usage (from the repo folder): python assets/make_assets.py assets/logo-source.png .
"""
import sys
from pathlib import Path
from PIL import Image, ImageDraw

src, repo = Path(sys.argv[1]), Path(sys.argv[2])
assets, web, inst = repo / "assets", repo / "web", repo / "installer"
assets.mkdir(exist_ok=True)

logo = Image.open(src).convert("RGBA")
alpha = logo.getchannel("A")
logo = logo.crop(alpha.getbbox())  # tight wordmark
a = logo.getchannel("A")
w, h = logo.size

# split symbol from text: first fully empty column run after the symbol
cols = [any(a.getpixel((x, y)) > 20 for y in range(0, h, 2)) for x in range(w)]
x = 0
while x < w and cols[x]:
    x += 1
symbol = logo.crop((0, 0, x, h))
symbol = symbol.crop(symbol.getchannel("A").getbbox())
text = logo.crop((x, 0, w, h))
text = text.crop(text.getchannel("A").getbbox())
print("wordmark", logo.size, "symbol", symbol.size)

def recolor(img, rgb):
    out = Image.new("RGBA", img.size, rgb + (0,))
    out.putalpha(img.getchannel("A"))
    return out

WHITE, DARK = (255, 255, 255), (15, 23, 42)
BLUE_TOP, BLUE_BOT = (59, 130, 246), (29, 78, 216)

def gradient(size, top=BLUE_TOP, bot=BLUE_BOT):
    gw, gh = size
    g = Image.new("RGBA", size)
    d = ImageDraw.Draw(g)
    for yy in range(gh):
        t = yy / max(gh - 1, 1)
        d.line([(0, yy), (gw, yy)], fill=tuple(round(top[i] + (bot[i] - top[i]) * t) for i in range(3)) + (255,))
    return g

def fit(img, box_w, box_h):
    s = min(box_w / img.width, box_h / img.height)
    return img.resize((max(1, round(img.width * s)), max(1, round(img.height * s))), Image.LANCZOS)

def app_icon(size):
    """White symbol on a blue rounded square (readable on light and dark taskbars)."""
    big = 1024
    bg = gradient((big, big))
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, big - 1, big - 1], radius=int(big * 0.22), fill=255)
    icon = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    icon.paste(bg, (0, 0), mask)
    sym = fit(recolor(symbol, WHITE), big * 0.66, big * 0.66)
    # optical centre: the cursor makes the symbol bottom-heavy, nudge it up a little
    icon.alpha_composite(sym, ((big - sym.width) // 2, (big - sym.height) // 2 - big // 40))
    return icon.resize((size, size), Image.LANCZOS)

# ---- logos
recolor(logo, (242, 244, 243)).save(assets / "logo-light.png")       # for dark backgrounds
recolor(logo, DARK).save(assets / "logo-dark.png")                  # for light backgrounds
recolor(symbol, (242, 244, 243)).save(assets / "symbol-light.png")
app_icon(1024).save(assets / "icon-1024.png")
app_icon(256).save(assets / "accessnow.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

# ---- web viewer
app_icon(192).save(web / "icon-192.png")
app_icon(512).save(web / "icon-512.png")
fit(recolor(logo, (242, 244, 243)), 10_000, 96).save(web / "logo.png")

# ---- desktop window: raw RGBA (no PNG decoder needed in the app)
def raw(img, path):
    img = img.convert("RGBA")
    path.write_bytes(img.tobytes())
    return img.size

print("window-icon", raw(app_icon(64), assets / "window-icon-64.rgba"))
print("header-logo", raw(fit(recolor(logo, (242, 244, 243)), 10_000, 64), assets / "header-logo.rgba"))

# ---- installer artwork (BMP, 200% sizes)
large = gradient((328, 628), (37, 99, 235), (17, 24, 39))
sym = fit(recolor(symbol, WHITE), 190, 190)
large.alpha_composite(sym, ((328 - sym.width) // 2, 170))
word = fit(recolor(text, WHITE), 240, 56)
large.alpha_composite(word, ((328 - word.width) // 2, 400))
large.convert("RGB").save(inst / "wizard-large.bmp")

small = Image.new("RGBA", (110, 116), (255, 255, 255, 255))
ic = app_icon(96)
small.alpha_composite(ic, ((110 - 96) // 2, (116 - 96) // 2))
small.convert("RGB").save(inst / "wizard-small.bmp")

# ---- README banner for light + dark GitHub themes
for name, col in (("banner-dark-bg", (242, 244, 243)), ("banner-light-bg", DARK)):
    fit(recolor(logo, col), 10_000, 120).save(assets / f"{name}.png")
print("done")
