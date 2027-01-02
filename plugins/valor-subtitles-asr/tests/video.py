import json, subprocess as sp, sys, time
video = sys.argv[1]
duration = int(float(sp.check_output(['ffprobe','-v','error','-show_entries','format=duration','-of','csv=p=0',video]))*1000)
assert duration >= 90000
p = sp.Popen(['target/debug/valor-subtitles-asr','serve','--stdio'], stdin=sp.PIPE,stdout=sp.PIPE)
def send(command,session,payload=b'',**data):
    p.stdin.write(json.dumps(dict(command=command,session=session,**data)).encode()+b'\n'+payload)
    p.stdin.flush()
def receive():
    event=json.loads(p.stdout.readline())
    assert event['event']!='error',event
    return event
def packets(event):
    a,b=event['start_ms'],event['end_ms']
    pcm=sp.check_output(['ffmpeg','-v','error','-ss',str(a/1000),'-i',video,'-t',str((b-a)/1000),'-map','0:a:0','-ar','16000','-ac','1','-f','f32le','-'])
    assert len(pcm)>0
    pcm=pcm[:(b-a)*64].ljust((b-a)*64,b'\0')
    for i in range(0,len(pcm),32000):
        chunk=pcm[i:i+32000]
        send('pcm',event['session'],chunk,position_ms=a+i//64,bytes=len(chunk))
        yield None
def fill(session,goal,cached=False):
    cues=[]
    while True:
        e=receive()
        assert e['session']==session
        if e['event']=='need_pcm':
            assert not cached
            list(packets(e))
        if e['event']=='segment':
            assert e['cached']==cached
            for c in e['cues']:
                assert e['start_ms']<=c['start_ms']<c['end_ms']<=e['end_ms']
                assert len(c['text'].splitlines())<=2 and all(len(line)<=42 for line in c['text'].splitlines())
            cues+=e['cues']
        if e.get('state')=='idle':
            assert e['through_ms']==goal
            return cues
t=time.monotonic()
send('start',1,position_ms=0,duration_ms=duration,language='en')
assert receive()['event']=='ready'
print('load',time.monotonic()-t)
t=time.monotonic()
first=fill(1,30000)
print('30s elapsed',time.monotonic()-t,'cues',len(first))
send('tick',1,position_ms=2000)
assert receive()['state']=='generating'
partial=packets(receive())
next(partial)
send('seek',2,position_ms=60000)
next(partial)
later=fill(2,90000)
print('after seek',len(later))
send('seek',3,position_ms=0)
assert fill(3,30000,True)==first
send('cancel',3)
assert receive()['event']=='cancelled'
send('shutdown',3)
assert p.wait(timeout=3)==0
assert first or later
print('passed')

def protocol_error(header):
    start = dict(command='start',session=1,language='en',duration_ms=duration,position_ms=0,lookahead_ms=10000)
    data = (json.dumps(start)+'\n'+json.dumps(header)+'\n').encode()
    result = sp.run(['target/debug/valor-subtitles-asr','serve','--stdio'],input=data,capture_output=True,timeout=30)
    assert result.returncode==1
    assert json.loads(result.stdout.splitlines()[-1])['event']=='error'

protocol_error(dict(command='pcm',session=1,position_ms=0,bytes=64001))
p = sp.Popen(['target/debug/valor-subtitles-asr','serve','--stdio'],stdin=sp.PIPE,stdout=sp.PIPE)
send('start',1,position_ms=0,duration_ms=duration,language='en',lookahead_ms=10000)
assert receive()['event']=='ready'
assert fill(1,10000)==[c for c in first if c['start_ms']<10000]
send('shutdown',1)
assert p.wait(timeout=3)==0
print('packet bounds and 10s lead passed')
