import json, statistics, csv, sys
from pathlib import Path

med = statistics.median
d = Path(sys.argv[1]).resolve()
builds = "af244eb 9b40732 8f3240a 33bec26 a1fd9cf 10a3c8d seek2".split()
for rate, folder in [(12, d), (32, d / "high")]:
    data = {}
    for file in ("short", "long"):
        if not (folder / file).exists():
            continue
        for line in (folder / file).read_text().splitlines():
            label, ok, events, times, stats, checked, buffers = json.loads(line)
            rev, src, trial = label.split("-")
            assert (
                ok
                and events == ["drop", "503", "delay"]
                and len(times) == len(buffers) == len(stats) == 4
                and int(checked[0]) > 0
            ), label
            assert (rev, src, trial) not in data
            data[rev, src, trial] = (
                list(map(float, times)),
                [int(x) for x, y in stats],
                [int(y) for x, y in stats],
                int(checked[0]),
                list(map(float, buffers)),
            )
    print(rate, len(data))
    if not data:
        continue
    if len(data) != 70:
        raise ValueError("Incomplete matrix")
    assert set(data) == {
        (rev, s, str(i))
        for rev in builds
        for s in ("direct", "zip")
        for i in range(1, 6)
    }
    with open(folder / "trials.csv", "w") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(
            "build source round final_playback_s startup_s seek_delayed_s seek_second_s seek_third_s stalls_total stalls_final max_gap_ms final_gap_ms verified_bytes start_buffer_s delayed_buffer_s second_buffer_s third_buffer_s disconnect http_503 delay_s low_disk_reported".split()
        )
        for (rev, s, i), (t, st, g, b, buf) in sorted(data.items()):
            w.writerow(
                [
                    rev,
                    s,
                    i,
                    600 if rate == 12 and i == "5" else 2,
                    *t,
                    sum(st),
                    st[-1],
                    max(g),
                    g[-1],
                    b,
                    *[round(x, 3) for x in buf],
                    1,
                    1,
                    4.5,
                    int(
                        "cause=low_disk" in (folder / f"{rev}-{s}-{i}.log").read_text()
                    ),
                ]
            )
    print("build source n median max delay_med normal_med stalls gap_ms buffer_med")
    for rev in builds:
        for src in ("direct", "zip"):
            rows = [v for (r, s, i), v in data.items() if r == rev and s == src]
            if not rows:
                continue
            t = [x for v in rows for x in v[0][1:]]
            print(
                rev,
                src,
                len(t),
                round(med(t), 3),
                max(t),
                med(v[0][1] for v in rows),
                round(med(x for v in rows for x in v[0][2:]), 3),
                sum(sum(v[1]) for v in rows),
                max(max(v[2]) for v in rows),
                round(med(x for v in rows for x in v[-1][1:]), 2),
            )
            if rev == "seek2":
                if med(t) >= 3 or max(t) > 8 or any(sum(v[1]) for v in rows):
                    print("FAIL", rate, src)
    print("bytes", sum(v[3] for v in data.values()))
