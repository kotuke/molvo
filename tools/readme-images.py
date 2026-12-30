"""Иллюстрации README из снимков Rune на демоданных, без доступа к микрофону.

Нужны macOS, Python 3 с Pillow, Molvo.app и файлы example.webp, keys.webp,
languages.webp со страницы https://kotuke.ru/molvo/ в одном каталоге.
Пример: python3 tools/readme-images.py ./shots /Applications/Molvo.app
"""
from math import exp
from pathlib import Path
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = Path(__file__).resolve().parents[1] / 'docs/images'
THEMES = {
    'light': ('fff5e7', 'ffba76', 'fca4a5', 'ead9ff'),
    'dark': ('17131f', 'a8461b', '852143', '382e63'),
}


def background(theme, size):
    # Три мягких цветовых пятна повторяют палитру знака «Эхо».
    base, *colors = [bytes.fromhex(c) for c in THEMES[theme]]
    field = Image.new('RGB', (144, 80))
    for x in range(field.width):
        for y in range(field.height):
            value = base
            for color, (cx, cy) in zip(colors, [(0, 0), (74, 95), (145, 4)]):
                t = exp(-((x - cx) ** 2 + (y - cy) ** 2) / 2400)
                value = [int(a + (b - a) * t) for a, b in zip(value, color)]
            field.putpixel((x, y), tuple(value))
    return field.resize(size, Image.Resampling.BICUBIC).convert('RGBA')


def place(canvas, shot, center, width, theme):
    scale = width / shot.width
    window = shot.resize((width, round(shot.height * scale)), Image.Resampling.LANCZOS)
    x, y = center[0] - width // 2, center[1] - window.height // 2
    shadow = Image.new('L', canvas.size)
    shadow.paste(window.getchannel('A'), (x, y + 18))
    ink = (33, 8, 4, 72) if theme == 'light' else (0, 0, 0, 140)
    mask = shadow.filter(ImageFilter.GaussianBlur(26)).point(lambda x: x * ink[3] / 255)
    canvas.paste(ink[:3] + (255,), (0, 0, *canvas.size), mask)
    canvas.alpha_composite(window, (x, y))


def render(shots, app):
    OUT.mkdir(parents=True, exist_ok=True)
    icon = OUT / 'icon.png'
    subprocess.run(['sips', '-s', 'format', 'png', app / 'Contents/Resources/Molvo.icns',
                    '--out', icon], check=True)
    # sips добавляет служебные EXIF и XMP. Для README нужны только пиксели.
    logo = Image.open(icon).convert('RGBA')
    logo.info.clear()
    logo.save(icon, optimize=True)
    # Скриншоты остаются светлыми и на тёмном фоне GitHub.
    live, keys, languages = [Image.open(shots / f'{name}.webp').convert('RGBA')
                             for name in ('example', 'keys', 'languages')]
    for theme in THEMES:
        hero = background(theme, (1280, 480))
        place(hero, live, (640, 232), 1060, theme)
        hero.convert('RGB').save(OUT / f'hero-{theme}.webp', quality=96, method=6)
        settings = background(theme, (1600, 1176))
        place(settings, keys, (424, 580), 680, theme)
        place(settings, languages, (1176, 580), 680, theme)
        settings.convert('RGB').save(OUT / f'settings-{theme}.webp', quality=94, method=6)

    social = background('light', (1280, 640))
    social.alpha_composite(logo.resize((148, 148)), (118, 65))
    draw = ImageDraw.Draw(social)
    for text, size, weight, baseline in [('Молво', 72, 'Bold', 137),
                                         ('Голосовой ввод на Mac без интернета', 38, 'Medium', 196)]:
        font = ImageFont.truetype('/System/Library/Fonts/SFNS.ttf', size)
        font.set_variation_by_name(weight)
        draw.text((282, baseline), text, font=font, fill='#281b20', anchor='ls')
    place(social, live, (640, 408), 1016, 'light')
    social.convert('RGB').save(OUT / 'social.png', optimize=True)


if __name__ == '__main__':
    render(Path(sys.argv[1]), Path(sys.argv[2]))
