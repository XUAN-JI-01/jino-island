"""Vector redraw of XUAN-JI's island expressions. Coordinates share one optical grid."""
from pathlib import Path

out=Path(__file__).resolve().parents[1]/'assets'/'dabai-faces'
out.mkdir(exist_ok=True)
white='#fff'; black='#17181a'; yellow='#ffca44'; blue='#54baff'; pink='#ff8293'
def path(d,fill='none',stroke='none',w=2):
    return f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>'
def line(d,c=white,w=2):return path(d,'none',c,w)
def disc(x,y,r,c):return f'<circle cx="{x}" cy="{y}" r="{r}" fill="{c}"/>'
def rect(x,y,w,h,r,c):return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{c}"/>'
def at(x,y,scale,obj):return f'<g transform="translate({x} {y}) scale({scale} {abs(scale)})">{obj}</g>'
def sparkle(x,y,r,c=yellow):return at(x,y,r,path('M0 -1 Q.12 -.2 1 0 Q.2 .12 0 1 Q-.12 .22 -1 0 Q-.22 -.16 0 -1Z',c))
def heart(x,y,s):return at(x,y,s,path('M0 2 C-9 -4 -5 -9 0 -5 C5 -10 9 -4 0 2Z',pink))
def rays(x,y):return at(x,y,1,line('M0 1 -3 -3 M4 0 2 -6 M8 -1 8 -5',yellow,2.8))
def drop(x,y,c):return at(x,y,1,path('M0 -6 C-1 -3 -6 1 -4 4 C-1 9 7 6 5 1Z',c)+line('M-2 0 -2 2','#d1f0ff',1))
def cheeks(x,y):return at(x,y,1,line('M0 0 -1 2 M3 0 2 2 M6 0 5 2',pink,1.4))
def eyes(i,blink):
    es=''
    for x in [22,45]:
        if i==12:
            es+=at(x,21,1,path('M-6 -3 Q0 -4 6 -3 L4 2 Q0 7 -4 2Z',white)+line('M-3 0 -1 -2','#aaafb7',1))
        elif i==4: es+=heart(x,23,.86)
        elif i==9:es+=disc(x,21,5,white)+disc(x,21,3.8,black)+sparkle(x-.5,20.5,2.8,white)
        elif i in (6,7,8,21): es+=at(x,21,1 if x==22 else -1,path('M-4 -1 Q0 0 4 -4 Q5 4 0 4 Q-3 4 -4 -1Z',white) if i!=6 else path('M-4 -4 4 -1 Q4 4 0 4 Q-5 3 -4 -4Z',white))
        elif i in (1,2,16,20,22,23,24):es+=at(x,21,1,line('M-4 0 Q0 -7 4 0',white,1.9))
        elif i in (17,19) or (x==45 and i in (3,15)):es+=at(x,21,1 if x==22 else -1,line('M-2.8 -3 3 0 -2.8 3',white,1.9))
        elif i==14:es+=at(x,21,1,line('M-4 0 Q0 6 4 0',white,1.8))
        elif blink:es+=at(x,21,1,line('M-2.7 0 2.7 0',white,1.4))
        elif i==5:es+=disc(x,21,4.4,white)+disc(x,21,2.25,black)
        else:es+=disc(x,21,3.25,white)
    return es
def illustration(i,blink):
    bridge=line('M26.7 21 Q33.5 21.4 40.4 21',white,.95)
    if i==19:bridge=line('M27 23 Q33 29 40 23',white,1.8)
    f=bridge+eyes(i,blink)
    if i in (1,5,23,24):f+=rays(11 if i in (5,23) else 45,8)
    if i in (2,22):f+=cheeks(13,26)+cheeks(48,26)
    if i in (3,9,12):f+=sparkle(51,7,5)+sparkle(58.5,11,2.6)
    if i in (4,15,20):f+=heart(55,8,1)+heart(61,10,.55)
    if i==6:f+=at(54,8,1,path('M0 5 Q-6 7 -6 1 Q-5 -2 -4 -4 L-3 -1 Q0 -6 -1 -8 Q6 -6 4 -2 L6 -3 Q9 5 0 5Z','#ff7748')+path('M-3 4 Q-3 2 0 -2 Q5 4 1 5Z',yellow))
    if i==7:f+=line('M20 25 Q19 27 20 29 L19 32 M46 25 Q48 27 47 29 L48 32',blue,3.2)
    if i==8:f+=drop(54,9,blue)
    if i==10:f+=line('M50 8 Q51 3 56 4 Q62 5 59 10 Q58 12 55 12 L55 14',blue,3.1)+disc(55,18,1.7,blue)
    if i==11:f+=disc(54,8,6,yellow)+rect(51,13,6,4,1,'#676c72')+line('M51.5 8 53.5 12 55.5 8',white,1)+line('M46 5 44 4 M48 1 47 0 M61 3 63 2 M62 9 64 9',yellow,1.4)
    if i==13:f+=line('M10 23 Q7 3 33 3 Q56 3 57 23','#7d9bff',2.6)+rect(7,14,6,15,2,blue)+rect(54,14,6,15,2,'#7c8bff')+line('M59 7 60 2 64 3 63 8','#da74ee',1.9)+disc(58.2,8,1.8,'#da74ee')+disc(62,9,1.8,'#da74ee')
    if i==14:f+=line('M47 6 54 6 48 12 55 12 M56 2 60 2 57 6 61 6',blue,1.9)
    if i==15:f+=line('M23 26 Q25 26 26 24',white,1.8)
    if i==16:f+=path('M33 25 38 24 Q40 30 35 30 Q33 30 33 25Z',pink)+line('M36 25 36.5 27','#cc536c',.8)
    if i==18:f+=cheeks(30,20)+cheeks(37,20)
    if i==19:f+=line('M9 12 6 9 M13 8 11 4 M56 8 58 4 M60 12 63 9',blue,1.8)
    if i==20:f+=heart(33.5,36,1.7)
    if i==21:f+=at(54,7,1,disc(-3,1,3.3,'#aec6d7')+disc(1,-1,4.7,'#aec6d7')+rect(-6,0,14,4,2,'#aec6d7')+path('M0 3 -3 8 0 8 -1 12 5 6 2 6 4 3Z',yellow)+line('M-6 6 -7 8 M7 6 6 8',blue,1.1))
    if i==22:f+=path('M44 9 55 0 58 14Z','#b77aef')+path('M49 5 51 3 56.5 10 57 13Z',yellow)+disc(55,.9,1.5,yellow)+line('M4 10 6 12 M6 5 9 6 M59 18 62 16',pink,1.6)+sparkle(9,3,2,blue)
    if i==23:
        f+=disc(33.5,30.5,8,'#e7a04c')
        for x,y in [(29,28),(33,25),(38,29),(32,32),(36,35)]:f+=disc(x,y,1,'#93572c')
    if i==24:f+=rect(24,27,20,11,1,yellow)+rect(23,25,22,4,1,'#ffac44')+rect(32,25,3,13,0,'#ff745e')+line('M34 25 Q25 25 29 21 Q31 20 34 25 Q37 19 40 22 Q42 25 34 25','#ff745e',1.5)
    if i==25: # Mail arrived: a sealed envelope tipped toward the cheek.
        f+=rect(43,4,16,11,2,'#73cda3')+line('M44 6 51 11 58 6',white,1.3)+line('M39 7 42 7 M37 11 40 11',blue,1.2)
    if i==26: # Listening: three dots in a speech bubble.
        f+=path('M45 4 Q45 2 48 2 H59 Q62 2 62 5 V10 Q62 13 59 13 H52 L48 16 V13 Q45 13 45 10Z','#bba2ec')
        for x in (49,53.5,58):f+=disc(x,7.5,.95,black)
    if i==27: # Carrying a file folder with both hands.
        f+=path('M22 29 V24 H31 L33 27 H45 V37 H22Z','#dca959')+path('M21 29 H46 L44 37 H23Z','#ffe09b')+disc(23,32,2.3,white)+disc(44,32,2.3,white)
    if i==28: # One minute left on the focus timer.
        f+=disc(55,9,7,'#ffaf79')+line('M53 1 57 1 M55 5 55 9 58 10',black,1.5)+line('M45 5 42 4 M46 10 42 10',yellow,1.4)
    if i==29: # A small charging spark.
        f+=path('M56 0 48 10 H53 L51 16 61 6 H56Z','#7bd696')+sparkle(46,4,2,yellow)
    if i in (20,23,24):f+=disc(25,34,4.5,black)+disc(25,34,3.1,white)+disc(42,34,4.5,black)+disc(42,34,3.1,white)
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 67 40" width="67" height="40">'+f+'</svg>'
for n in range(30):
    for b in (0,1):
        art = illustration(n,b)
        (out/f'{n:02}-{b}.svg').write_text(art, encoding='utf-8')
        # Only swap the face ink. Hearts, headphones, tears and other props keep their colours.
        dark = art.replace(black, '#f4f5f7').replace(white+'"', '#23262b"')
        (out/f'{n:02}-{b}-ink.svg').write_text(dark, encoding='utf-8')
