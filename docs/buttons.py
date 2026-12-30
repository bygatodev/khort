"""Кнопки завантаження для README: docs/buttons.py. Потрібні fonttools і rsvg-convert."""
import subprocess, pathlib
D=str(pathlib.Path(__file__).parent)
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
A=D+'/../assets/'
FN={w:TTFont(A+f'ui-{w}.ttf') for w in (400,600)}
def text(s,x,y,size,w,col):
    f=FN[w]; gs=f.getGlyphSet(); cm=f.getBestCmap(); k=size/f['head'].unitsPerEm; o=''; p=0
    for c in s:
        g=cm[ord(c)]; pen=SVGPathPen(gs); gs[g].draw(pen); o+=f'<path transform="translate({p},0)" d="{pen.getCommands()}"/>'; p+=gs[g].width
    return f'<g fill="{col}" transform="translate({x},{y}) scale({k},{-k})">{o}</g>', p*k
K='#FFFFFF'
S=f'fill="none" stroke="{K}" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"'
# Власні піктограми 80x80, без чужих логотипів
I={
'arrow':f'<g {S.replace('"7"','"10"')}><path d="M40 8v42M22 34l18 18 18-18M10 72h60"/></g>',
'win':f'<g {S}><rect x="8" y="12" width="64" height="56" rx="8"/><path d="M8 28h64"/></g><g fill="{K}"><circle cx="19" cy="20.5" r="3"/><circle cx="29" cy="20.5" r="3"/></g>',
'usb':f'<g {S}><rect x="22" y="30" width="36" height="44" rx="8"/><path d="M29 30V8h22v22"/></g>',
'phone':f'<g {S}><rect x="20" y="6" width="40" height="68" rx="9"/><path d="M36 62h8"/></g>',
'term':f'<g {S}><rect x="8" y="12" width="64" height="56" rx="8"/><path d="M22 30l11 10-11 10M42 51h15"/></g>',
'box':f'<g {S}><path d="M40 7l29 16v34L40 73 11 57V23zM11 23l29 16 29-16M40 39v34M25 15l29 16"/></g>'}
B=[('download','win','Windows','10 and 11, no admin rights','Windows','10 та 11, без прав адміна'),
('get-portable','usb','Portable','A zip, nothing to install','Портативна','Архів, без встановлення'),
('get-android','phone','Android','8 and newer, APK file','Android','8 і новіші, файл APK'),
('get-deb','box','Linux .deb','Ubuntu, Debian, Mint','Linux .deb','Ubuntu, Debian, Mint'),
('get-linux','term','Linux AppImage','Any other system','Linux AppImage','Будь-яка інша система')]
def make(out,left,title,sub,right=None):
    t,w=text(title,160,75,50,600,K); s,w2=text(sub,160,124,31,400,K); assert max(w,w2)+160<(740 if not right else 650),(title,w,w2)
    r=f'<g transform="translate(628,44)">{I[right]}</g>' if right else ''
    svg=f'<svg xmlns="http://www.w3.org/2000/svg" width="760" height="168"><rect x="4" y="4" width="752" height="160" rx="32" fill="#2F86F0"/><g transform="translate(52,44)">{I[left]}</g>{t}{s}{r}</svg>'
    subprocess.run(['rsvg-convert','-o',out],input=svg.encode(),check=True)
for f,i,a,sa,b,sb in B:
    make(f'{D}/{f}.png','arrow',a,sa,i); make(f'{D}/{f}.uk.png','arrow',b,sb,i)
