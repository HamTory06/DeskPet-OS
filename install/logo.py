#!/usr/bin/python3
"""Render the bundled Plymouth assets during ARM64 installation."""
from pathlib import Path
import sys


def make(dest):
    from PIL import Image, ImageFont, ImageDraw, ImageFilter
    k=3
    def rect(x,y,w,h):
        return (x*k,y*k,(x+w)*k,(y+h)*k)
    layer=Image.new("RGB",(800*k,480*k))
    ink=ImageDraw.Draw(layer)
    for x in (286,462):
        ink.rounded_rectangle(rect(x,115,52,111),radius=26*k,fill="#78ffe2")
    ink.arc(rect(356,224,88,57),start=15,end=165,fill="#78ffe2",width=10*k)
    glow=layer.filter(ImageFilter.GaussianBlur(18*k))
    from PIL import ImageChops
    logo=ImageChops.add(layer,Image.blend(Image.new("RGB",layer.size),glow,.48))
    text=ImageDraw.Draw(logo)
    font=ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",19*k)
    text.text((400*k,359*k),"DeskPet OS  1.0",font=font,fill="#9ab5af",anchor="mm")
    flat=logo.resize((800,480),Image.Resampling.LANCZOS)
    flat.save(dest/"momo.png",compress_level=4)
    flat.transpose(Image.Transpose.ROTATE_90).save(dest/"portrait.png",compress_level=4)


if __name__=="__main__":
    make(Path(sys.argv[1]))
