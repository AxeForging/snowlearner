import numpy as np, re, wave, datetime as D, sys
d='rec'; sr=48000
x=np.frombuffer(open(d+'/rec.raw','rb').read(),'<i2').astype(float)/32768
start=float(open(d+'/rec.start').read())
day=D.datetime.utcfromtimestamp(start); OFF=1.945; s0=day.hour*3600+day.minute*60+day.second+day.microsecond/1e6
logs=[]
for l in open(d+'/app.log'):
    m=re.match(r'(\d+):(\d+):([\d.]+) playing the (.*) \(',l)
    if m: logs.append((int(m[1])*3600+int(m[2])*60+float(m[3])-s0-OFF, m[4]))
def pk(t,w=0.012):
    i=int(t*sr); seg=x[i:i+int(0.15*sr)]
    h=int(w*sr); e=np.sqrt(np.convolve(seg**2,np.ones(h)/h,'valid'))
    return 20*np.log10(e.max()+1e-9), 20*np.log10(abs(seg).max()+1e-9)
print('seconds',len(x)/sr,'peak',abs(x).max())
for t,w in logs:
    if w in ('fire person landed','comet impact','blaze summon','blaze impact','meteor rock hit'):
        a,b=pk(t-0.01); print(round(t,3),w,'rms12ms %.1f peak %.1f dBFS'%(a,b))
