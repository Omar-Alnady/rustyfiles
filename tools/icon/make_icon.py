from PIL import Image, ImageDraw, ImageFilter, ImageEnhance, ImageChops
import numpy as np

SRC="/downloads/image-50e5cfdf.jpg"
S=1024
im=Image.open(SRC).convert("RGB")

# head-and-shoulders crop (face centred, chin/shoulders included)
crop=im.crop((68,6,304,242)).resize((S,S), Image.LANCZOS)

a=np.asarray(crop).astype(np.float32)/255.0

# --- grade: deep blacks, warm gold light, natural skin ---
# luminance
lum=(0.2126*a[...,0]+0.7152*a[...,1]+0.0722*a[...,2])
# crush blacks and lift contrast (S-curve around 0.35)
x=np.clip((lum-0.10)/0.90,0,1)
curve=x**1.35                      # deepen shadows
curve=np.clip(curve*1.10,0,1)
ratio=np.where(lum>1e-4, curve/np.maximum(lum,1e-4), 0)[...,None]
g=a*ratio
# warm gold in the highlights only (keeps skin from going orange)
hi=np.clip((curve-0.45)/0.55,0,1)[...,None]
gold=np.array([1.14,1.02,0.80],dtype=np.float32)
g=g*(1-hi*0.55)+ (g*gold)*(hi*0.55)
# cool the deepest shadows slightly toward neutral black
sh=np.clip((0.22-curve)/0.22,0,1)[...,None]
g=g*(1-sh*0.35)
g=np.clip(g,0,1)

img=Image.fromarray((g*255).astype(np.uint8))

# --- background treatment: radial falloff to near-black + gold glow behind the head ---
yy,xx=np.mgrid[0:S,0:S].astype(np.float32)
cx,cy=S*0.50,S*0.40
r=np.sqrt(((xx-cx)/(S*0.62))**2+((yy-cy)/(S*0.62))**2)
fall=np.clip(1.0-(r**2)*0.85,0,1)             # vignette
glow=np.exp(-(((xx-cx)**2+(yy-cy)**2)/(2*(S*0.30)**2)))
arr=np.asarray(img).astype(np.float32)/255.0
arr=arr*(fall[...,None]*0.92+0.08)
gold_layer=np.array([0.79,0.63,0.20],dtype=np.float32)
arr=np.clip(arr+ (glow*0.10)[...,None]*gold_layer, 0,1)
img=Image.fromarray((arr*255).astype(np.uint8))
img=ImageEnhance.Color(img).enhance(1.06)
img=ImageEnhance.Brightness(img).enhance(1.06)
img=ImageEnhance.Contrast(img).enhance(1.05)

# --- circular icon with gold ring on deep black ---
base=Image.new("RGBA",(S,S),(0,0,0,0))
# deep black-gold radial background
bg=np.zeros((S,S,3),dtype=np.float32)
d=np.clip(1-r,0,1)[...,None]
bg[:]=np.array([0.05,0.045,0.04],dtype=np.float32)
bg=bg+ (d**2)*np.array([0.28,0.20,0.06],dtype=np.float32)*0.55
bgimg=Image.fromarray((np.clip(bg,0,1)*255).astype(np.uint8)).convert("RGBA")

mask=Image.new("L",(S,S),0)
ImageDraw.Draw(mask).ellipse((24,24,S-24,S-24),fill=255)
mask=mask.filter(ImageFilter.GaussianBlur(1.5))
base.paste(bgimg,(0,0),mask)
base.paste(img,(0,0),mask)

# gold ring (gradient-ish: two arcs)
ring=Image.new("RGBA",(S,S),(0,0,0,0))
dr=ImageDraw.Draw(ring)
for i,col in enumerate([(150,116,40,255),(201,162,39,255),(240,214,130,255)]):
    off=24-i*3
    dr.ellipse((off,off,S-off,S-off),outline=col,width=7 if i==1 else 4)
ring=ring.filter(ImageFilter.GaussianBlur(0.6))
base=Image.alpha_composite(base,ring)

base.save("/tmp/icon/c-1024.png")
sizes=[16,24,32,48,64,128,256]
base.resize((256,256),Image.LANCZOS).save("/tmp/icon/c-256.png")
base.resize((32,32),Image.LANCZOS).save("/tmp/icon/c-32.png")
base.resize((16,16),Image.LANCZOS).save("/tmp/icon/c-16.png")
base.save("/tmp/icon/c.ico", sizes=[(s,s) for s in sizes])
print("ok")
