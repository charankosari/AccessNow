from pathlib import Path
import json, subprocess, wave, importlib.util
import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageOps

ROOT=Path(__file__).resolve().parent
MEDIA=ROOT/'media'
BUILD=ROOT/'build'
BUILD.mkdir(exist_ok=True)
W,H=1080,1920
OFF='#F2F4F3'; DARK='#141414'; RED='#F4433A'
LOGO=ROOT.parent/'assets/brand/accessnow-logo-f2f4f3-transparent.png'

def run(args):
    r=subprocess.run(['ffmpeg','-hide_banner','-loglevel','error','-y',*map(str,args)],capture_output=True,text=True)
    if r.returncode:raise RuntimeError(r.stderr[-3500:])

def f(size,bold=True):return ImageFont.truetype('C:/Windows/Fonts/impact.ttf' if bold else 'C:/Windows/Fonts/segoeui.ttf',size)

def text(im,words,y,size=110,color=OFF,center=False):
    dr=ImageDraw.Draw(im)
    for line in words.split('\n'):
        x=(W-dr.textlength(line,font=f(size)))/2 if center else 76
        dr.text((x,y),line,font=f(size),fill=color)
        y+=round(size*1.10)

def label(im,words,y,color='#9FA4A1',size=26):
    ImageDraw.Draw(im).text((78,y),words,font=f(size,False),fill=color)

def paste(im,path,box,crop=None):
    source=Image.open(path).convert('RGBA')
    if crop:source=source.crop(crop)
    ratio=min(box[2]/source.width,box[3]/source.height)
    source=source.resize((round(source.width*ratio),round(source.height*ratio)),Image.Resampling.LANCZOS)
    x=box[0]+(box[2]-source.width)//2;y=box[1]+(box[3]-source.height)//2
    im.alpha_composite(source,(x,y))

def logo(im,y,width=900):
    a=Image.open(LOGO).convert('RGBA');a=a.crop(a.getchannel('A').getbbox());a=a.resize((width,round(a.height*width/a.width)),Image.Resampling.LANCZOS);im.alpha_composite(a,((W-width)//2,y))

def app_panel(im,which='anydesk-connect.png',variant=0,y=640):
    # Unaltered official UI detail, cut to a different static crop on each beat.
    crop=[(800,120,2200,650),(0,0,1600,410),(1100,0,3157,410)][variant]
    panel=Image.new('RGBA',(940,620),'#FAFAFA')
    paste(panel,MEDIA/which,(0,0,940,620),crop)
    im.alpha_composite(panel,(70,y))
    label(im,'ANYDESK / OFFICIAL INTERFACE',y+645,size=23)

shots=[
 # start, duration, kind, display words
 (0,1.4,'hook','EVER TRIED'),
 (1.4,1.4,'hook-app','THIS APP?'),
 (2.8,1.6,'help','HELPING\nSOMEONE…'),
 (4.4,1.6,'ended','SESSION\nENDED.'),
 (6,1.2,'reconnect','CONNECT.\nAGAIN.'),
 (7.2,.8,'reconnect-button','AGAIN.'),
 (8,1,'repeat','AND AGAIN.'),
 (9,.5,'reconnect-button','AGAIN.'),
 (9.5,.5,'repeat','AGAIN.'),
 (10,2,'reaction','THAT\nGETS OLD.'),
 (12,2,'intro','TRY THIS.'),
 (14,1.5,'limit','NO SESSION'),
 (15.5,1.5,'limit2','TIME LIMIT.'),
 (17,1.7,'browser','YOUR COMPUTER.\nIN A BROWSER.'),
 (18.7,1.8,'phone','EVEN ON\nYOUR PHONE.'),
 (20.5,1,'qr','SCAN.'),
 (21.5,1.3,'password','ENTER PASSWORD.'),
 (22.8,.7,'ready',"YOU'RE IN."),
 (23.5,1,'free','FREE.'),
 (24.5,1,'open','OPEN SOURCE.'),
 (25.5,1,'self','SELF-HOSTED.'),
 (26.5,1.5,'cta','WANT THE LINK?'),
 (28,2,'end','COMMENT\n“ACCESS”'),
]

def art(kind,words,i):
    light=kind in ['ended','reconnect-button','repeat']
    im=Image.new('RGBA',(W,H),OFF if light else DARK)
    dr=ImageDraw.Draw(im)
    if kind=='hook':
        label(im,'REMOTE DESKTOP USERS — THIS ONE IS FOR YOU.',200,size=27)
        text(im,words,340,138)
        paste(im,MEDIA/'anydesk-logo.png',(110,600,860,180))
        app_panel(im,'anydesk-app.png',0,970)
    elif kind=='hook-app':
        text(im,'HAVE YOU\nTRIED ANYDESK?',220,127)
        app_panel(im,'anydesk-connect.png',0,650)
        text(im,'RECOGNIZE THIS?',1450,76,color='#8B918D')
    elif kind=='help':
        text(im,words,210,150)
        app_panel(im,'anydesk-app.png',0,710)
        label(im,'UNTIL THE CONNECTION CUTS OUT.',1530,color=OFF,size=34)
    elif kind=='ended':
        dr.rectangle((0,0,W,45),fill=RED)
        label(im,'MID-SESSION.',260,color='#4D5350',size=34)
        text(im,words,500,195,RED)
        dr.line((78,1090,1002,1090),fill=RED,width=5)
        text(im,'NOW YOU HAVE\nTO RECONNECT.',1210,95,DARK)
        label(im,'RECONNECT SITUATION / DRAMATIZATION',1630,color='#6F7471',size=23)
    elif kind in ['reconnect','repeat','reconnect-button']:
        text(im,words,260,150,DARK if light else OFF)
        if kind=='reconnect-button':
            # Crop of the actual connect arrow, not a fabricated vendor dialog.
            paste(im,MEDIA/'anydesk-connect.png',(210,790,660,430),(2850,50,3135,190))
            text(im,'RECONNECT.',1410,85,RED)
        else:
            app_panel(im,'anydesk-connect.png',1 if kind=='reconnect' else 2,770)
            label(im,'BACK TO CONNECTING.',1510,color='#686F6A' if light else '#AFB5B0',size=33)
    elif kind=='reaction':
        # transparent text/scrim for the one real reaction insert
        im=Image.new('RGBA',(W,H),(0,0,0,0))
        ImageDraw.Draw(im).rectangle((0,1260,W,H),fill=(0,0,0,215))
        text(im,words,1320,150)
    elif kind=='intro':
        label(im,'A DIFFERENT WAY TO REMOTE IN.',280,size=32)
        text(im,words,460,160)
        logo(im,890,920)
        label(im,'ACCESS YOUR COMPUTER. KEEP GOING.',1320,color=OFF,size=32)
    elif kind in ['limit','limit2']:
        text(im,words,180,128)
        paste(im,MEDIA/'accessnow-ready.png',(120,450,840,1260),(25,135,455,645))
        label(im,'ACCESSNOW / BROWSER INTERFACE',1720,size=25)
    elif kind in ['browser','phone','password','ready']:
        im=Image.new('RGBA',(W,H),(0,0,0,0))
        # Captions stay above the real screen recording, never cover the form.
        ImageDraw.Draw(im).rectangle((0,0,W,350),fill=DARK)
        text(im,words,145,90)
        ImageDraw.Draw(im).rectangle((0,1740,W,H),fill=DARK)
        label(im,'ACCESSNOW / INTERFACE DEMO',1780,size=25)
    elif kind=='qr':
        im=Image.new('RGBA',(W,H),(0,0,0,0))
        ImageDraw.Draw(im).rectangle((0,1250,W,H),fill=(0,0,0,220))
        text(im,words,1370,180)
        label(im,'QR SCAN / ILLUSTRATIVE FOOTAGE',1740,size=25)
    elif kind in ['free','open','self']:
        logo(im,270,840)
        text(im,words,790,145 if kind!='self' else 140)
        label(im,{'free':'NO APP SUBSCRIPTION.','open':'APACHE 2.0.','self':'YOU HOST IT.'}[kind],1170,color=OFF,size=42)
        paste(im,MEDIA/'accessnow-ready.png',(230,1330,620,430),(25,135,455,645))
    elif kind in ['cta','end']:
        logo(im,370,900)
        text(im,words,850,125 if kind=='cta' else 160)
        if kind=='end':label(im,"I'LL SEND IT TO YOU.",1300,color=OFF,size=37)
        label(im,'github.com/charankosari/AccessNow',1640,color='#A4ABA6',size=30)
    out=BUILD/f'art-{i:02d}.png';im.save(out);return out

def audio():
    rate=48000
    voice=np.zeros(30*rate,dtype=np.float32)
    start=0;timing=[]
    for v in json.loads((ROOT/'voices.json').read_text()):
        arr=np.frombuffer(subprocess.check_output(['ffmpeg','-v','error','-i',str(MEDIA/(v['id']+'.mp3')),'-ac','1','-ar',str(rate),'-f','f32le','-']),dtype=np.float32)
        active=np.flatnonzero(np.abs(arr)>.008)
        if len(active):arr=arr[max(0,active[0]-800):min(len(arr),active[-1]+2000)]
        fit=max(1,len(arr)/rate/(v['duration']-.12))
        src=BUILD/(v['id']+'.wav')
        with wave.open(str(src),'wb') as w:w.setparams((1,2,rate,0,'NONE',''));w.writeframes((arr*32767).astype('<i2').tobytes())
        fitted=BUILD/(v['id']+'-fit.wav')
        run(['-i',src,'-af',f'atempo={fit},apad','-t',v['duration'],'-ac','1','-ar',rate,fitted])
        with wave.open(str(fitted),'rb') as w:arr=np.frombuffer(w.readframes(w.getnframes()),dtype='<i2').astype(np.float32)/32768
        pos=round(start*rate);n=min(len(arr),len(voice)-pos);voice[pos:pos+n]+=arr[:n]
        timing.append({**v,'start':start,'tempo':fit});start+=v['duration']
    bed=np.zeros_like(voice)
    rng=np.random.default_rng(72)
    def put(at,a):
        pos=round(at*rate);n=min(len(a),len(bed)-pos)
        if n>0:bed[pos:pos+n]+=a[:n]
    # Original restrained 112 BPM percussion bed; dry during the reconnect punch.
    beat=60/112
    for at in np.arange(0,30,beat/2):
        if 4.3<at<6 or 9.5<at<12:continue
        t=np.arange(round(.045*rate))/rate
        hat=rng.normal(0,1,len(t))*np.exp(-t*100)*.014
        put(at,hat)
    for at in np.arange(0,30,beat):
        if 4.3<at<6 or 9.5<at<12:continue
        t=np.arange(round(.22*rate))/rate
        kick=np.sin(2*np.pi*(48*t+8*(1-np.exp(-t*30))))*np.exp(-t*22)*(.12 if at>=12 else .07)
        put(at,kick)
    for at in [4.4,6,7.2,8,9,9.5]:
        t=np.arange(round(.085*rate))/rate
        put(at,np.sin(2*np.pi*130*t)*np.exp(-t*50)*.16)
    t=np.arange(round(.6*rate))/rate
    put(12,np.sin(2*np.pi*48*t)*np.exp(-t*8)*.2)
    for at in np.arange(12,30,beat*2):
        t=np.arange(round(.2*rate))/rate
        put(at+.05,(np.sin(2*np.pi*220*t)+np.sin(2*np.pi*330*t))*.013*np.exp(-t*17))
    # Duck sound design below narration.
    envelope=np.convolve(np.abs(voice[::480]),np.ones(8)/8,mode='same')
    duck=np.interp(np.arange(len(voice)),np.arange(len(envelope))*480,np.where(envelope>.02,.43,1))
    mix=np.clip(voice*.93+bed*duck,-.98,.98)
    with wave.open(str(ROOT/'audio.wav'),'wb') as w:w.setparams((1,2,rate,0,'NONE',''));w.writeframes((mix*32767).astype('<i2').tobytes())
    (ROOT/'timing.json').write_text(json.dumps(timing,indent=2),encoding='utf-8')
    print('Audio ready. Maximum fit:',round(max(x['tempo'] for x in timing),2),flush=True)

def main():
    audio();rendered=[]
    for i,(start,dur,kind,words) in enumerate(shots):
        overlay=art(kind,words,i);out=BUILD/f'shot-{i:02d}.mp4'
        args=['-threads','2','-filter_complex_threads','1']
        source=None;seek=0
        if kind=='reaction':source=ROOT.parent/'promo-reel/media/frustrated.mp4';seek=3
        if kind=='qr':source=ROOT.parent/'promo-reel/media/qrstock.mp4';seek=1
        if kind in ['browser','phone','password','ready']:
            source=MEDIA/'accessnow-browser.webm';seek={'browser':1.2,'phone':2.7,'password':3.7,'ready':5.2}[kind]
        if source:
            args+=['-ss',seek,'-i',source,'-loop','1','-i',overlay]
            args+=['-filter_complex',f'[0:v]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,setsar=1,fps=30[b];[b][1:v]overlay=shortest=1,format=yuv420p[v]','-map','[v]']
        else:args+=['-loop','1','-framerate','30','-i',overlay,'-vf','format=yuv420p']
        args+=['-t',dur,'-an','-r','30','-c:v','libx264','-preset','veryfast','-crf','18','-threads','2',out]
        run(args);rendered.append(out);print(f'{i+1}/{len(shots)} {kind}',flush=True)
    listing=BUILD/'concat.txt';listing.write_text('\n'.join("file '"+p.as_posix()+"'" for p in rendered),encoding='utf-8')
    final=ROOT/'AccessNow-promo-AnyDesk-hook-v2.mp4'
    run(['-f','concat','-safe','0','-i',listing,'-i',ROOT/'audio.wav','-c:v','copy','-c:a','aac','-b:a','192k','-af','loudnorm=I=-16:TP=-1.5:LRA=8','-t','30','-movflags','+faststart',final])
    sheet=Image.new('RGB',(1080,1280),'#303030')
    for i,t in enumerate([.3,1.6,3,4.7,6.3,7.5,8.5,10.4,12.5,14.3,16,17.5,19.5,20.7,21.7,23,24,25,26,27,28.5,29,29.5,29.8]):
        out=BUILD/f'check-{i:02d}.jpg';run(['-ss',t,'-i',final,'-frames:v','1','-vf','scale=180:320',out]);im=Image.open(out);ImageDraw.Draw(im).text((6,6),str(t)+'s',font=f(16),fill='yellow');sheet.paste(im,((i%6)*180,(i//6)*320))
    sheet.save(ROOT/'contact-sheet.jpg');print('DONE',final,flush=True)

if __name__=='__main__':main()
