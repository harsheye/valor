import subprocess as sp,os,json,signal,pathlib
import tempfile
workspace=tempfile.TemporaryDirectory()
d=pathlib.Path(workspace.name)
env=dict(os.environ,VALOR_ASR_MODEL_DIR=str(d))
bad=dict(env,HTTPS_PROXY='http://127.0.0.1:1',https_proxy='http://127.0.0.1:1',NO_PROXY='',no_proxy='')
def run(cmd,code=0,e=env):
 r=sp.run(['target/debug/valor-subtitles-asr','models',*cmd.split()],env=e,capture_output=True,text=True)
 assert r.returncode==code,r.stdout[-500:]
 return [json.loads(x)['event'] for x in r.stdout.splitlines()]
assert run('install en')[-1]=='installed'
assert run('install ru',0,bad)==['cached']*2
assert run('remove silero-vad',1)==['error']
assert run('install tinylid',1,bad).count('retry')==2
proc=sp.Popen(['target/debug/valor-subtitles-asr','models','install','fr'],env=env,stdout=sp.PIPE,text=True)
for line in proc.stdout:
 if json.loads(line)['event']=='progress':
  proc.send_signal(signal.SIGINT)
  break
assert proc.wait(timeout=10)==130
assert sorted(p.name for p in d.iterdir())==['.lock','en-ru-uk.tzf.gz','silero_vad.onnx.gz']
with (d/'en-ru-uk.tzf.gz').open('r+b') as f:f.write(b'bad')
assert run('verify en',1)==['verification','error']
assert run('install en')[-1]=='installed'
assert run('verify uk')==['verification']
assert run('remove en')==['removed']
assert run('remove silero-vad')==['removed']
print('passed')
