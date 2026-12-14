import numpy as np, zlib, struct, re, datetime as D
sr=48000; OFF=1.945
x=np.frombuffer(open('rec/rec.raw','rb').read(),'<i2').astype(float)/32768
start=float(open('rec/rec.start').read()); day=D.datetime.utcfromtimestamp(start)
s0=day.hour*3600+day.minute*60+day.second+day.microsecond/1e6
ev=[]
for l in open('rec/app.log'):
    m=re.match(r'(\d+):(\d+):([\d.]+) playing the (.*) \(',l)
    if m: ev.append((int(m[1])*3600+int(m[2])*60+float(m[3])-s0-OFF,m[4]))
W,H=1400,260
def panel(t0,t1,marks):
    im=np.full((H,W,3),255,np.uint8)
    im[H//2,:]=(200,200,200)
    for c in range(W):
        a=int((t0+(t1-t0)*c/W)*sr); b=int((t0+(t1-t0)*(c+1)/W)*sr)
        seg=x[a:b]; 
        if len(seg)==0: continue
        hi=int(H/2-seg.max()*(H/2-4)); lo=int(H/2-seg.min()*(H/2-4))
        im[min(hi,lo):max(hi,lo)+1,c]=(30,60,160)
    for t,w in marks:
        if t0<=t<t1:
            c=int((t-t0)/(t1-t0)*W)
            col=(220,30,30) if w=='fire person landed' else (20,140,40)
            im[:,c]=col if w=='fire person landed' else col
    return im
def png(im,path):
    raw=b''.join(b'\0'+im[r].tobytes() for r in range(im.shape[0]))
    def ch(t,d): return struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
    open(path,'wb').write(b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',struct.pack('>IIBBBBB',im.shape[1],im.shape[0],8,2,0,0,0))+ch(b'IDAT',zlib.compress(im.tobytes() and raw,9))+ch(b'IEND',b''))
marks=[(t,w) for t,w in ev if w in('fire person landed','comet impact','blaze summon')]
a=panel(42.6,46.1,marks); b=panel(57.9,59.4,marks)
sep=np.full((6,W,3),120,np.uint8)
png(np.vstack([a,sep,b]),'ember-land.png')
import wave
def wav(t0,t1,p):
    w=wave.open(p,'wb');w.setnchannels(1);w.setsampwidth(2);w.setframerate(sr)
    w.writeframes((x[int(t0*sr):int(t1*sr)]*32767).astype('<i2').tobytes());w.close()
wav(42.6,46.1,'comet-and-ember-land.wav'); wav(57.9,59.4,'summon-and-ember-land.wav')
