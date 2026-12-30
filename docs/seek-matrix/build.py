"""Build instrumented historical players in an isolated scratch directory."""

import subprocess as sp, pathlib, sys, json, shutil

P = pathlib.Path
d = P(sys.argv[1]).resolve()
d.mkdir(parents=True, exist_ok=True)
rate = int(sys.argv[2])
assert rate in (12, 32)
revisions = "af244eb 9b40732 8f3240a 33bec26 a1fd9cf 10a3c8d seek2".split()
lab = d / "lab"
src = P("crates/valor-player/src")
lab.mkdir()
sp.run(
    ["tar", "-x", "-C", lab],
    input=sp.check_output(
        ["git", "archive", "af244eb", "Cargo.toml", "Cargo.lock", "crates"]
    ),
    check=True,
)
for rev in revisions:
    print(rev, flush=True)
    base = "10a3c8d" if rev == "seek2" else rev
    sp.run(
        ["tar", "-x", "-C", lab],
        input=sp.check_output(["git", "archive", base, str(src)]),
        check=True,
    )
    if rev == "seek2":
        sp.run(
            ["git", "apply", P(__file__).resolve().with_name("seek2.patch")],
            cwd=lab,
            check=True,
        )

    def patch(file, key, val):
        path = lab / src / file
        s = path.read_text()
        assert s.count(key) == 1, key
        path.write_text(s.replace(key, val))

    for file, out, arg in [
        ("disk_cache.rs", "stream", "&block[..n]"),
        ("remote_zip.rs", "socket", "&data[a..b]"),
    ]:
        key = f"{out}.write_all({arg})?;"
        patch(file, key, key + f" crate::range_plan::verify_block(pos,{arg});")
    with open(lab / src / "range_plan.rs", "a") as h:
        h.write("""
pub(crate) static CHECKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) fn verify_block(pos:u64, bytes:&[u8]){
 use std::{os::unix::fs::FileExt,fs::File,sync::OnceLock};
 static SRC:OnceLock<File>=OnceLock::new();
 let f=SRC.get_or_init(||File::open(std::env::var_os("FIXTURE").unwrap()).unwrap());
 let mut expected=vec![0;bytes.len()];
 if f.read_exact_at(&mut expected,pos).is_err() || blake3::hash(&expected)!=blake3::hash(bytes){eprintln!("BAD_CHECKSUM {pos}");std::process::abort();}
 CHECKED.fetch_add(bytes.len() as u64,std::sync::atomic::Ordering::Relaxed);
}
""")
    if rate == 12:
        patch(
            "service.rs",
            "(73., 2.), (8., 2.), (58., sustain)",
            "(473., 2.), (208., 2.), (58., sustain)",
        )
    patch(
        "service.rs",
        "ram_mib: 256, disk_mb: 256, retention_minutes: 0",
        "ram_mib: 256, disk_mb: 64, retention_minutes: 0",
    )
    patch(
        "service.rs",
        "landed = Some(pts);",
        'landed = Some(pts); println!("buffer={} verified={}",player.core.lock().mpv.as_ref().unwrap().get_property::<f64>("demuxer-cache-duration").unwrap_or_default(),crate::range_plan::CHECKED.load(std::sync::atomic::Ordering::Relaxed));',
    )
    patch(
        "service.rs",
        'println!("advanced to {pts:.3}s',
        'println!("checked={}",crate::range_plan::CHECKED.load(std::sync::atomic::Ordering::Relaxed)); println!("advanced to {pts:.3}s',
    )
    result = sp.check_output(
        [
            "cargo",
            "test",
            "--locked",
            "--offline",
            "--release",
            "-p",
            "valor-player",
            "--lib",
            "--no-run",
            "--target-dir",
            P.cwd() / "target",
            "--message-format=json-render-diagnostics",
        ],
        cwd=lab,
        text=True,
    )
    exe = next(
        x["executable"]
        for x in map(json.loads, result.splitlines())
        if x.get("executable")
    )
    shutil.copy2(exe, d / rev)
