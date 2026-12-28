"""Generate the Windows icon from vector primitives in the same Qt runtime."""
from pathlib import Path
import struct
from PySide6.QtCore import QBuffer,QByteArray,QIODevice,QRectF,Qt
from PySide6.QtGui import QColor,QPainter,QPainterPath,QImage,QPen

def icon(n):
    image=QImage(n,n,QImage.Format.Format_ARGB32_Premultiplied)
    image.fill(Qt.GlobalColor.transparent)
    p=QPainter(image)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(n/128,n/128)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(QColor("#0b1d1a"))
    p.drawRoundedRect(QRectF(2,2,124,124),37,37)
    p.setBrush(QColor("#06100f"))
    p.drawRoundedRect(QRectF(8,9,112,109),32,32)
    p.setBrush(QColor("#67f3de"))
    for x in (27,83):
        p.drawRoundedRect(QRectF(x,31,18,39),9,9)
    path=QPainterPath()
    path.moveTo(49,82)
    path.quadTo(64,97,79,82)
    p.setPen(QPen(QColor("#67f3de"),7,Qt.PenStyle.SolidLine,Qt.PenCapStyle.RoundCap))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawPath(path)
    p.end()
    buf=QByteArray()
    f=QBuffer(buf)
    f.open(QIODevice.OpenModeFlag.WriteOnly)
    assert image.save(f,"PNG")
    f.close()
    return bytes(buf)

if __name__=="__main__":
    images=[(n,icon(n)) for n in (16,24,32,48,64,128,256)]
    start=6+16*len(images)
    entries=struct.pack("<HHH",0,1,len(images))
    for n,b in images:
        entries+=struct.pack("<4BHHII",n%256,n%256,0,0,1,32,len(b),start)
        start+=len(b)
    Path(__file__).with_name("momo.ico").write_bytes(entries+b"".join(b for _,b in images))
