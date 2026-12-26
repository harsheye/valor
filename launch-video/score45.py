import numpy as np, wave
sr=48000
a=np.zeros((sr*45,2))
r=np.random.default_rng(45)
def add(at,dur,fn,pan=0):
 start=int(at*sr); n=min(len(a)-start,int(sr*dur))
 if n<=0:return
 t=np.arange(n)/sr
 signal=fn(t)*np.minimum(1,(dur-t)*55)
 a[start:start+n]+=signal[:,None]*np.sqrt([1-pan,1+pan])
def osc(c):return np.sin(2*np.pi*c)
def noise(t,k):
 x=r.standard_normal(len(t));return np.convolve(x,np.ones(k)/k,'same')
for i in range(90):
 b=i*.5;root=[55,43.654,65.406,48.999][(i//8)%4]
 if i>=82:root=55
 if i<82 or i==82:
  add(b,.45,lambda t:osc(47*t+3*(1-np.exp(-38*t)))*np.exp(-10*t)*.63)
  add(b,.49,lambda t:(osc(root*t)+.25*osc(root*2*t))*np.minimum(t*20,1)*np.exp(-4*t)*.32)
 if i%4==0 or i==82:
  for k,f in enumerate([2,3,4,4.7568 if root==55 else 5.04]):
   add(b,3,lambda t:osc(t*root*f+.03*osc(.5*t))*np.sin(np.pi*t/3)**1.3*.066,(-1)**k*.55)
 if 5<=i<82:
  if i%2:add(b,.25,lambda t:(noise(t,6)*.32+.09*osc(192*t))*np.exp(-18*t))
  for j in range(2):
   f=root*[8,12,16,12,18,16,12,6][(i*2+j)%8]
   add(b+j*.25,.6,lambda t:(osc(t*f)+.3*osc(t*f*2))*np.minimum(1,250*t)*np.exp(-10*t)*.076,.5*(-1)**j)
   add(b+.125+j*.25,.1,lambda t:noise(t,1)*np.exp(-63*t)*.048,.35*(-1)**i)
for b in [0,1.75,3,5,8,11,12.5,15,17,18.5,21,23,25.5,28,29,30,31,32,33,35,37,37.75,38.5,39.25,40,41]:
 if b:add(b-.33,.5,lambda t:noise(t,15)*np.exp(-((t-.32)/.1)**2)*.36)
 add(b,.75,lambda t:.28*osc(39*t+1.5*(1-np.exp(-35*t)))*np.exp(-6*t))
for i,f in enumerate([220,330,440,660]):
 add(41+i*.125,3,lambda t:.13*osc(f*t)*np.minimum(1,t*90)*np.exp(-1.7*t),(-1)**i*.25)
a=np.tanh(a*1.55)*.93
a[-sr:]*=np.linspace(1,0,sr)[:,None]
with wave.open('public/board45/score.wav','wb') as w:
 w.setparams((2,2,sr,0,'NONE',''));w.writeframes((a*32767).astype('<i2').tobytes())
