from pathlib import Path
import json, subprocess, wave, math
import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent
MEDIA = ROOT / 'media'
BUILD = ROOT / 'build'
BUILD.mkdir(exist_ok=True)
W, H, FPS = 1080, 1920, 30
WHITE = '#F2F4F3'
RED = '#FF5864'
BG = '#151515'
FONT = 'C:/Windows/Fonts/segoeuib.ttf'
REGULAR = 'C:/Windows/Fonts/segoeui.ttf'
LOGO = ROOT.parent / 'assets/brand/accessnow-logo-f2f4f3-transparent.png'

def run(args):
    result = subprocess.run(['ffmpeg','-hide_banner','-loglevel','error','-y',*map(str,args)],capture_output=True,text=True)
    if result.returncode:
        raise RuntimeError(result.stderr[-4000:])

def duration(path):
    return float(subprocess.check_output(['ffprobe','-v','error','-show_entries','format=duration','-of','default=nw=1:nk=1',str(path)],text=True))

def font(size,bold=True):
    return ImageFont.truetype(FONT if bold else REGULAR,size)

def wrap(draw,text,size,width=880):
    f=font(size)
    lines=[]
    for paragraph in text.split('\n'):
        line=''
        for word in paragraph.split():
            test=(line+' '+word).strip()
            if draw.textlength(test,font=f)>width and line:
                lines.append(line);line=word
            else:line=test
        lines.append(line)
    return lines

def textblock(draw,text,y,size=100,color=WHITE,width=880,center=False):
    lines=wrap(draw,text,size,width)
    for line in lines:
        x=(W-draw.textlength(line,font=font(size)))/2 if center else 92
        draw.text((x,y),line,font=font(size),fill=color,stroke_width=0)
        y+=int(size*1.20)
    return y

def logo_on(image,y,width=860):
    logo=Image.open(LOGO).convert('RGBA')
    logo=logo.crop(logo.getchannel('A').getbbox())
    logo=logo.resize((width,round(logo.height*width/logo.width)),Image.Resampling.LANCZOS)
    image.alpha_composite(logo,((W-width)//2,y))

# Every entry is a static card or a real footage excerpt. No interpolated graphics.
shots=[
 dict(t=0,d=.5,kind='count',text='00:03'),
 dict(t=.5,d=.5,kind='count',text='00:02'),
 dict(t=1,d=.5,kind='count',text='00:01'),
 dict(t=1.5,d=.5,kind='count',text='00:00',sub='DISCONNECTED'),
 dict(t=2,d=2,video='frustrated',ss=1.4,text="Fixing mom's laptop.",sub='RIGHT IN THE MIDDLE OF IT.',pain=True),
 dict(t=4,d=2,video='frustrated',ss=4,text='SESSION\nENDED',sub="FREE PLAN. TIME'S UP.",pain=True),
 dict(t=6,d=.7,video='frustrated',ss=6,text='Reconnect.',sub='HERE WE GO AGAIN.',pain=True),
 dict(t=6.7,d=.6,video='frustrated',ss=6.7,text='New code.',sub='HERE WE GO AGAIN.',pain=True),
 dict(t=7.3,d=.7,video='frustrated',ss=7.3,text='Start over.',sub='HERE WE GO AGAIN.',pain=True),
 dict(t=8,d=1,video='frustrated',ss=1.4,text='Again.',sub='SAME PROBLEM.',pain=True),
 dict(t=9,d=1,video='frustrated',ss=1.4,text='And again.',sub='SAME PROBLEM.',pain=True),
 dict(t=10,d=2,kind='question',text='What if it had\nno time limit?',sub='THERE IS ANOTHER WAY.'),
 dict(t=12,d=1,kind='logo',text='Meet AccessNow.'),
 dict(t=13,d=1.5,video='happy',ss=0,text='No session\ntime limit.',sub='ACCESSNOW'),
 dict(t=14.5,d=1.5,video='happy',ss=2,text='Keep going.',sub='NO COUNTDOWN TO ZERO.'),
 dict(t=16,d=1.5,video='phone',ss=4,text='Any browser.',sub='YOUR COMPUTER. WITH YOU.',illustrative=True),
 dict(t=17.5,d=1.5,video='phone',ss=10,text='Even your\nphone.',sub='YOUR COMPUTER. WITH YOU.',illustrative=True),
 dict(t=19,d=1,video='qrstock',ss=1,text='Scan the QR.',sub='SIMPLE TO CONNECT.',illustrative=True),
 dict(t=20,d=1,video='qrstock',ss=2,text='Enter your\npassword.',sub='THEN CONNECT.',illustrative=True),
 dict(t=21,d=1.5,video='happy',ss=4,text='Free.',sub='NO SUBSCRIPTION.'),
 dict(t=22.5,d=1.5,kind='source',text='Open source.\nSelf-hosted.',sub='BUILT TO BE YOURS.'),
 dict(t=24,d=2,kind='question',text="So what's\nthe catch?",sub='WHAT DOES IT COST?'),
 dict(t=26,d=2,kind='price',text='₹0 / $0',sub='NO SUBSCRIPTION. ZERO APP FEES.'),
 dict(t=28,d=2,kind='end',text='Comment “ACCESS”',sub='FOR THE LINK.'),
]

def make_art(s,i):
    isvideo='video' in s
    im=Image.new('RGBA',(W,H),(0,0,0,0) if isvideo else BG)
    dr=ImageDraw.Draw(im)
    if isvideo:
        # A fixed scrim keeps captions readable without altering the source shot.
        scrim=Image.new('RGBA',(W,H))
        ar=np.zeros((H,W,4),dtype=np.uint8)
        ar[:,:,3]=np.interp(np.arange(H),[0,300,850,1150,1500,1919],[85,0,0,110,235,255]).astype(np.uint8)[:,None]
        im.alpha_composite(Image.fromarray(ar));dr=ImageDraw.Draw(im)
        dr.text((92,150), 'ACCESSNOW' if not s.get('pain') else 'REMOTE ACCESS / THE RESET LOOP',font=font(30),fill=WHITE)
        if s.get('illustrative'):
            dr.text((92,1170),'ILLUSTRATIVE STOCK FOOTAGE',font=font(22,False),fill='#C8CBC9')
        dr.text((92,1290),s['sub'],font=font(27),fill=RED if s.get('pain') else '#B9C2BE')
        textblock(dr,s['text'],1350,106,RED if s.get('pain') and 'ENDED' in s['text'] else WHITE)
    else:
        kind=s.get('kind')
        if kind=='count':
            dr.text((92,200),'FREE PLAN / SESSION TIMER',font=font(30),fill='#B6B9B8')
            textblock(dr,s['text'],600,210,RED,center=True)
            if s.get('sub'):textblock(dr,s['sub'],900,83,RED,center=True)
            else:textblock(dr,'Time is running out.',980,44,center=True)
            dr.text((92,1635),'REMOTE ACCESS SHOULD NOT FEEL LIKE THIS.',font=font(29),fill='#A9AFAC')
        elif kind=='logo':
            textblock(dr,'MEET',570,38,center=True)
            logo_on(im,780,900)
            textblock(dr,'Remote access. Your way.',1110,46,center=True)
        elif kind=='source':
            logo_on(im,280,700)
            dr.text((92,660),s['sub'],font=font(28),fill='#B9C2BE')
            textblock(dr,s['text'],760,106)
            textblock(dr,'Apache 2.0',1190,42,color='#B9C2BE')
        elif kind=='price':
            dr.text((92,450),'THE APP COSTS',font=font(30),fill='#B9C2BE')
            textblock(dr,s['text'],650,165,center=True)
            textblock(dr,'No subscription.\nZero app fees.',1050,65,center=True)
            textblock(dr,'Your connection / hosting costs may apply.',1540,29,color='#ABB1AE',center=True)
        elif kind=='end':
            logo_on(im,440,900)
            textblock(dr,s['text'],900,72,center=True)
            textblock(dr,s['sub'],1040,35,center=True)
            textblock(dr,'github.com/charankosari/AccessNow',1400,35,center=True)
        else:
            dr.text((92,400),s['sub'],font=font(30),fill='#B9C2BE')
            textblock(dr,s['text'],650,108)
    art=BUILD/f'art-{i:02d}.png';im.save(art)
    return art

def make_audio():
    rate=48000
    mix=np.zeros(rate*30,dtype=np.float32)
    voices=json.loads((ROOT/'voices.json').read_text())
    timeline=[];start=0
    for v in voices:
        src=MEDIA/(v['id']+'.mp3')
        raw=subprocess.check_output(['ffmpeg','-v','error','-i',str(src),'-ac','1','-ar',str(rate),'-f','f32le','-'])
        arr=np.frombuffer(raw,dtype=np.float32)
        loud=np.flatnonzero(np.abs(arr)>.008)
        if len(loud):arr=arr[max(0,loud[0]-1000):min(len(arr),loud[-1]+1800)]
        trimmed=BUILD/(v['id']+'-trim.wav')
        with wave.open(str(trimmed),'wb') as wav:
            wav.setparams((1,2,rate,0,'NONE','not compressed'));wav.writeframes((arr*32767).astype('<i2').tobytes())
        target=v['duration']-.08
        factor=max(1,len(arr)/rate/target)
        adjusted=BUILD/(v['id']+'-fit.wav')
        run(['-i',trimmed,'-af',f'atempo={factor:.6f},apad','-t',v['duration'],'-ar',rate,'-ac','1',adjusted])
        with wave.open(str(adjusted),'rb') as wav: samples=np.frombuffer(wav.readframes(wav.getnframes()),dtype='<i2').astype(np.float32)/32768
        length=min(len(samples),len(mix)-round(start*rate))
        mix[round(start*rate):round(start*rate)+length]+=samples[:length]*.92
        timeline.append(dict(**v,start=start,tempo=factor));start+=v['duration']
    # Original synthesized cues. No third party music.
    def beep(at,freq,dur=.09,level=.15):
        t=np.arange(round(dur*rate))/rate
        a=np.sin(2*np.pi*freq*t)*np.sin(np.pi*t/dur)**2*level
        pos=round(at*rate);mix[pos:pos+len(a)]+=a[:len(mix)-pos]
    for t in [0,.5,1]:beep(t,900)
    beep(1.5,170,.22,.16)
    beep(12,65,.28,.22)
    beep(19,1200,.06,.1)
    mix=np.clip(mix,-.98,.98)
    with wave.open(str(ROOT/'narration-and-cues.wav'),'wb') as wav:
        wav.setparams((1,2,rate,0,'NONE','not compressed'));wav.writeframes((mix*32767).astype('<i2').tobytes())
    (ROOT/'timing.json').write_text(json.dumps(timeline,indent=2),encoding='utf-8')
    def stamp(t):
        ms=round(t*1000);return f'{ms//3600000:02d}:{ms//60000%60:02d}:{ms//1000%60:02d},{ms%1000:03d}'
    (ROOT/'AccessNow-promo.srt').write_text('\n\n'.join(f"{i+1}\n{stamp(v['start'])} --> {stamp(v['start']+v['duration'])}\n{v['narration']}" for i,v in enumerate(timeline)),encoding='utf-8')
    print('Audio prepared. Maximum speed fit:',round(max(v['tempo'] for v in timeline),2),flush=True)

def main():
    make_audio()
    rendered=[]
    for i,s in enumerate(shots):
        art=make_art(s,i);out=BUILD/f'shot-{i:02d}.mp4'
        args=['-threads','2','-filter_complex_threads','1']
        if 'video' in s:
            args+=['-ss',s['ss'],'-i',MEDIA/(s['video']+'.mp4'),'-loop','1','-i',art,
                   '-filter_complex',f'[0:v]scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},setsar=1,fps={FPS}[base];[base][1:v]overlay=0:0:shortest=1,format=yuv420p[v]','-map','[v]']
        else:
            args+=['-loop','1','-framerate',FPS,'-i',art,'-vf','format=yuv420p']
        args+=['-t',s['d'],'-an','-r',FPS,'-c:v','libx264','-preset','veryfast','-crf','19','-threads','2',out]
        run(args);rendered.append(out)
        print(f'Rendered shot {i+1}/{len(shots)} ({s["t"]:.1f}s)',flush=True)
    listing=BUILD/'concat.txt'
    listing.write_text('\n'.join("file '"+p.as_posix()+"'" for p in rendered),encoding='utf-8')
    final=ROOT/'AccessNow-promo-stock-30s.mp4'
    run(['-f','concat','-safe','0','-i',listing,'-i',ROOT/'narration-and-cues.wav','-c:v','copy','-c:a','aac','-b:a','192k','-af','loudnorm=I=-16:TP=-1.5:LRA=9','-t','30','-movflags','+faststart',final])
    sheet=Image.new('RGB',(1080,960),'#292929')
    for i,t in enumerate([.2,1.7,2.5,4.5,6.8,9.2,10.5,12.2,13.5,16.5,19.3,20.3,21.5,22.8,24.5,26.5,28.5,29.8]):
        p=BUILD/f'check-{i:02d}.jpg'
        run(['-ss',t,'-i',final,'-frames:v','1','-vf','scale=180:320',p])
        img=Image.open(p);ImageDraw.Draw(img).text((8,6),f'{t:.1f}s',font=font(16),fill='yellow')
        sheet.paste(img,((i%6)*180,(i//6)*320))
    sheet.save(ROOT/'contact-sheet.jpg')
    print('DONE:',final,flush=True)

if __name__=='__main__':main()
