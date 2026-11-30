from PIL import Image, ImageDraw
import math
from pathlib import Path

out = Path(__file__).parent / 'assets'
for name in ['orbit', 'pulse']:
    frames = []
    for frame in range(48):
        im = Image.new('RGB', (480, 320), '#202724' if name == 'orbit' else '#d8d7c8')
        draw = ImageDraw.Draw(im)
        t = frame / 48 * math.tau
        if name == 'orbit':
            for radius in [48, 83, 120]:
                draw.ellipse((240-radius, 160-radius, 240+radius, 160+radius), outline='#516358', width=1)
            draw.ellipse((223, 143, 257, 177), fill='#dfcba4')
            for i, radius in enumerate([48, 83, 120]):
                angle = t + i * 2
                x, y = 240 + math.cos(angle)*radius, 160 + math.sin(angle)*radius
                draw.ellipse((x-7, y-7, x+7, y+7), fill=['#c1d9c4','#a8bbb8','#d2b594'][i])
        else:
            for i in range(7):
                x = 93 + i * 49
                height = 60 + 100 * (.5 + .5 * math.sin(t + i * .6))
                draw.rounded_rectangle((x,160-height/2,x+26,160+height/2),radius=13,fill='#526458')
        frames.append(im)
    frames[0].save(out / (name + '.gif'), save_all=True, append_images=frames[1:], duration=50, loop=0, optimize=True)
print('Created two seamless animated GIF samples')
