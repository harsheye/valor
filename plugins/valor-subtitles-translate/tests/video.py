import json
import os
import pathlib
import subprocess as sp
import sys
import tempfile
import time

video = sys.argv[1]
target = sys.argv[2] if len(sys.argv)>2 else 'fr'
info = json.loads(sp.check_output(['ffprobe','-v','error','-show_entries','format=duration:stream=codec_type','-of','json',video]))
types = [s['codec_type'] for s in info['streams']]
assert 'audio' in types and 'video' in types and 'subtitle' not in types
duration = int(float(info['format']['duration'])*1000)
assert duration>=30000
temp = tempfile.TemporaryDirectory()
os.environ['VALOR_ASR_CACHE_DIR'] = temp.name
def launch(binary):
    return sp.Popen([binary,'serve','--stdio'], stdin=sp.PIPE,stdout=sp.PIPE)
def send(p,command,payload=b'',**fields):
    p.stdin.write(json.dumps(dict(command=command,session=1,**fields)).encode()+b'\n'+payload)
    p.stdin.flush()
def receive(p):
    event=json.loads(p.stdout.readline())
    assert event['event']!='error',event
    return event
def stop(p):
    send(p,'shutdown')
    assert p.wait(timeout=10)==0
asr=launch(os.environ['ASR'])
send(asr,'start',position_ms=0,duration_ms=duration,language='en',lookahead_ms=30000)
cues=[]
while True:
    event=receive(asr)
    if event['event']=='need_pcm':
        a,b=event['start_ms'],event['end_ms']
        audio=sp.check_output(['ffmpeg','-nostdin','-v','error','-ss',str(a/1000),'-i',video,'-t',str((b-a)/1000),'-map','0:a:0','-ar','16000','-ac','1','-f','f32le','-'])
        assert audio
        audio=audio[:(b-a)*64].ljust((b-a)*64,b'\0')
        for i in range(0,len(audio),32000):
            chunk=audio[i:i+32000]
            send(asr,'pcm',chunk,bytes=len(chunk),position_ms=a+i//64)
    if event['event']=='segment':
        cues.extend(event['cues'])
    if event.get('state')=='idle':
        break
stop(asr)
assert len(cues)>=2
for i,c in enumerate(cues):
    c['id']=i
for reload in [False,True]:
    tr=launch(os.environ['TR'])
    t=time.monotonic()
    send(tr,'translate',source='en',target=target,cues=cues)
    e=receive(tr)
    print('elapsed',round(time.monotonic()-t,3),'seconds',len(cues),'cues',e['sentences'],'sentences',e['cache_hits'],'hits')
    assert e['event']=='translated' and e['consumed']==len(cues)
    for c,r in zip(cues,e['cues'],strict=True):
        assert all(c[k]==r[k] for k in ('id','start_ms','end_ms'))
        assert r['original']==c['text'] and r['text'].strip()
    if reload:
        assert e['sentences']==e['cache_hits'] and saved==e['cues']
    else:
        saved=e['cues']
        print(saved[:2])
        assert any(c['text']!=c['original'] for c in saved)
    stop(tr)
if target=='hi' and '7 AM' in saved[0]['original']:
    assert '79' not in saved[0]['text'] and '7' in saved[0]['text']
