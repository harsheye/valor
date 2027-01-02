import json, os, pathlib, subprocess as sp, sys, tempfile

video = sys.argv[1]
duration = int(float(sp.check_output(['ffprobe','-v','error','-show_entries','format=duration','-of','csv=p=0',video]))*1000)
assert duration>=60000
workspace=tempfile.TemporaryDirectory()
os.environ['VALOR_ASR_CACHE_DIR']=workspace.name
def run(language,lead,track=0,media='test',cached=False):
    p=sp.Popen(['target/debug/valor-subtitles-asr','serve','--stdio'],stdin=sp.PIPE,stdout=sp.PIPE)
    def send(command,payload=b'',**fields):
        p.stdin.write(json.dumps(dict(command=command,session=1,**fields)).encode()+b'\n'+payload)
        p.stdin.flush()
    def read():
        e=json.loads(p.stdout.readline())
        assert e['event']!='error',e
        return e
    send('start',media_id=media,audio_track=track,language=language,position_ms=0,duration_ms=duration,lookahead_ms=lead)
    ready=read()
    assert ready['event']=='ready'
    segments=[]
    requests=[]
    while True:
        e=read()
        if e['event']=='need_pcm':
            assert not cached,e
            a,b=e['start_ms'],e['end_ms']
            requests.append(a)
            pcm=sp.check_output(['ffmpeg','-v','error','-ss',str(a/1000),'-i',video,'-t',str((b-a)/1000),'-map','0:a:0','-ar','16000','-ac','1','-f','f32le','-'])
            assert pcm
            pcm=pcm[:(b-a)*64].ljust((b-a)*64,b'\0')
            for i in range(0,len(pcm),32000):
                chunk=pcm[i:i+32000]
                send('pcm',chunk,position_ms=a+i//64,bytes=len(chunk))
        if e['event']=='detected':
            print(e)
            assert e['language']=='en'
        if e['event']=='segment':
            segments.append(e['cached'])
        if e.get('state')=='idle':
            break
    exports=[]
    for fmt in ('srt','vtt'):
        send('export',format=fmt)
        e=read()
        assert e['event']=='export' and e['language']==('en' if language=='auto' else language)
        assert not e['complete']
        if e['count']:
            path=pathlib.Path(workspace.name)/('output.'+fmt)
            path.write_text(e['text'])
            times=sp.check_output(['ffprobe','-v','error','-show_entries','packet=pts_time,duration_time','-of','csv=p=0',path]).splitlines()
            assert len(times)==e['count']
            if exports: assert times==previous
            previous=times
        exports.append(e['text'])
    send('shutdown')
    assert p.wait(timeout=5)==0
    print(language,lead,'requests',requests,'cached',segments,'cues',e['count'])
    return exports,segments

first,flags=run('auto',30000)
assert flags==[False]*3 and 'train' in first[0].lower()
assert run('auto',30000,cached=True)==(first,[True]*3)
assert run('en',30000,cached=True)==(first,[True]*3)
extended,flags=run('en',40000)
assert flags==[True]*3+[False]
assert run('en',10000,track=1)[1]==[False]
assert run('ru',10000)[1]==[False]
assert run('en',40000,cached=True)==(extended,[True]*4)
next(pathlib.Path(workspace.name).rglob('10000.json')).write_text('corrupt')
assert run('en',40000)[1].count(False)==1
print('reload, export, track/language isolation and repair passed')
