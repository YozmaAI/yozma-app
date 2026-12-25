"""Yozma's released Windows program with another Uzbek speech model inside.

python yigish.py <released setup.exe> <old uz.tzf> <new uz.tzf> <out setup.exe> [makensis]
The released program holds the old model as one block; the new one, of the same size, takes its place.
"""
import hashlib, pathlib, subprocess, sys, tempfile

VERSION = "0.5.1"

def main(setup, old, new, out, makensis="makensis"):
    here = pathlib.Path(__file__).resolve().parent
    work = pathlib.Path(tempfile.mkdtemp())
    subprocess.run(["7z", "x", "-y", f"-o{work}", setup, "Yozma.exe"], check=True, stdout=subprocess.DEVNULL)
    exe = bytearray((work / "Yozma.exe").read_bytes())
    old, new = pathlib.Path(old).read_bytes(), pathlib.Path(new).read_bytes()
    assert new[:5] == old[:5] == b"TZF3B", "not a tzf model"
    assert len(new) == len(old), f"sizes differ: {len(old)} and {len(new)}"
    at = exe.find(old)
    assert at > 0 and exe.find(old, at + 1) < 0, "the old model is not in the program once"
    exe[at:at + len(old)] = new
    (work / "Yozma.exe").write_bytes(exe)
    out = pathlib.Path(out).resolve()
    d = "/D" if sys.platform == "win32" else "-D"
    subprocess.run([makensis, d + "OUT=" + str(out), d + "APP=" + str(pathlib.Path(setup).resolve()),
                    d + "EXE=" + str(work / "Yozma.exe"), d + "VERSION=" + VERSION, str(here / "sinov.nsi")],
                   check=True, stdout=subprocess.DEVNULL)
    print("model at", at, "program", hashlib.sha256(exe).hexdigest())
    print(out.name, out.stat().st_size, hashlib.sha256(out.read_bytes()).hexdigest())

main(*sys.argv[1:])
