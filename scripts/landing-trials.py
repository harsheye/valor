"""Run one release player at a time. The input file holds a private seekable ZIP URL."""
import argparse
import os
from pathlib import Path
import random
import re
import statistics
import subprocess
import json

def run(args, mode, sustain):
    env = dict(os.environ, VALOR_TRIAL=mode, VALOR_ADAPTIVE_RANGES="1",
               VALOR_PLAYBACK_SOURCE=str(args.source), VALOR_PLAYBACK_SECONDS=str(sustain))
    proc = subprocess.Popen([args.binary, "--ignored", "--nocapture", "live_remote_playback_and_seeks"],
                            env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    points = {}
    errors = []
    current = None
    for line in proc.stdout:
        if m := re.search(r"begin target=(\d+) ms=(\d+)", line):
            current = points[m[1]] = dict(start=int(m[2]))
        if m := re.search(r"ordered offset=(\d+) hash=(\w+) ms=(\d+)", line):
            if current is not None and 'digest' not in current:
                current.update(offset=int(m[1]), digest=m[2], prefix=(int(m[3])-current['start'])/1000)
        if m := re.search(r"target=(\d+) first_pts=.* landed=([\d.]+)s", line):
            points[m[1]]['moving'] = float(m[2])
        if m := re.search(r"advanced to .*stalls=(\d+)", line):
            current['stalls'] = int(m[1])
        if m := re.search(r"origin_status=(\d+)", line):
            errors.append(int(m[1]))
        if 'permission' in line or 'fresh link' in line:
            errors.append('source denied')
        if line.startswith(('target=', 'advanced to ', 'inspected in ', 'test result:')):
            print(line.rstrip(), flush=True)
    return dict(mode=mode, points=points, errors=errors, passed=proc.wait()==0, sustain=sustain)

def summary(rows):
    checks = {}
    anchors = {}
    valid = bool(rows)
    for row in rows:
        valid &= row['passed'] and not row['errors'] and set(row['points']) == {'0','73','8','58'}
        for target, point in row['points'].items():
            valid &= point.get('stalls') == 0 and 'moving' in point
            if row['mode'] != 'adaptive':
                valid &= 'prefix' in point and 'digest' in point
                anchors.setdefault(target, set()).add(point.get('offset'))
    for row in rows:
        for target, point in row['points'].items():
            if 'digest' in point:
                checks.setdefault(point['offset'],set()).add(point['digest'])
    print('Distinct hashes by byte offset', {k:len(v) for k,v in checks.items()})
    valid &= all(len(v) == 1 for v in [*anchors.values(), *checks.values()])
    for mode in sorted(set(r['mode'] for r in rows)):
        pts = [p for r in rows if r['mode']==mode for k,p in r['points'].items() if k!='0']
        for key in ['prefix','moving']:
            values = [p[key] for p in pts if key in p]
            if values:
                print(mode,key,len(values),'median',statistics.median(values),'max',max(values))
                if key == 'moving':
                    valid &= statistics.median(values) < 3 and max(values) <= 8
        if mode != 'adaptive':
            valid &= len(pts) >= 15
    print('Errors', [e for r in rows for e in r['errors']])

    return valid


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary',type=Path)
    parser.add_argument('source',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--soak',action='store_true')
    args=parser.parse_args()
    modes=['long','four','eight']*5
    random.Random(73).shuffle(modes)
    if args.soak:
        modes=['adaptive']
    rows=[]
    with args.output.open('x') as out:
        for mode in modes:
            print('trial',len(rows)+1,mode,flush=True)
            row=run(args,mode,600 if args.soak else 2)
            print(json.dumps(row),file=out,flush=True)
            rows.append(row)
            if row['errors'] or not row['points']:
                break
    if not summary(rows) or len(rows) != len(modes):
        raise SystemExit('Playback acceptance criteria failed')
