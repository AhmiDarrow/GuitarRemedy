"""Gathers the signed packages into target/release-upload and writes latest.json for them.
One list serves both updaters:

- GuitarRemedy 0.3.x (Tauri 2's updater plugin) reads `platforms["windows-x86_64-nsis"]`,
  then `platforms["windows-x86_64"]`: `url` and `signature` (the base64 of the minisign
  `.sig` text), checked against the key in src-tauri/tauri.conf.json, and `version`
  (semver, newer than its own) and an RFC 3339 `pub_date`.
- GuitarRemedy 1.x reads its platform's `url`, `signature`, `sha256` and `size`.

  python pack/latest_json.py        (from remedyui/; after the packages are built and signed)
  python pack/latest_json.py --dist <signed files> --out <upload folder>
                                    (the release workflow: the draft's files, signed there)

The Linux program is built in WSL without the update key, so it is signed here (needs
minisign and REMEDY_UPDATE_KEY, the decoded key: see README.md).
"""
import argparse, base64, datetime, hashlib, json, os, pathlib, shutil, subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIST, LINUX = ROOT / "target" / "remedy" / "dist", ROOT / "target" / "remedy" / "dist-linux"
OUT = ROOT / "target" / "release-upload"
REPO = "https://github.com/AhmiDarrow/GuitarRemedy"
NAME = "GuitarRemedy"


def main():
    global DIST, LINUX, OUT
    args = argparse.ArgumentParser()
    args.add_argument("--dist", type=pathlib.Path, help="every package and its .sig in one folder")
    args.add_argument("--out", type=pathlib.Path)
    a = args.parse_args()
    if a.dist:
        DIST = LINUX = a.dist.resolve()
    if a.out:
        OUT = a.out.resolve()
    assert OUT not in (DIST, LINUX), "--out is emptied first: give a folder of its own"
    version = (ROOT / "Cargo.toml").read_text(encoding="utf-8").split('version = "', 1)[1].split('"', 1)[0]
    setup = DIST / f"{NAME}_{version}_x64-setup.exe"
    apk = DIST / f"{NAME}_{version}_universal.apk"
    program = LINUX / f"{NAME}_{version}_linux-x86_64"
    files = [setup, DIST / f"{NAME}_{version}_x64-portable.zip", apk]
    if program.exists():
        if not pathlib.Path(f"{program}.sig").exists():
            subprocess.run(["minisign", "-S", "-s", os.environ["REMEDY_UPDATE_KEY"], "-m", str(program),
                            "-x", f"{program}.sig", "-t", program.name], check=True, input="\n", text=True)
        files += [program, *LINUX.glob(f"*{version}*.tar.gz")]
    for f in (setup, apk):
        assert pathlib.Path(f"{f}.sig").exists(), f"{f.name} is not signed: set REMEDY_UPDATE_KEY and package again"
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.iterdir():
        old.unlink()
    for f in files:
        shutil.copy(f, OUT / f.name)
        if pathlib.Path(f"{f}.sig").exists():
            shutil.copy(f"{f}.sig", OUT / f"{f.name}.sig")

    def entry(f):
        data = f.read_bytes()
        signature = pathlib.Path(f"{f}.sig").read_text(encoding="utf-8")
        assert signature.startswith("untrusted comment:"), f"{f.name}.sig is not a minisign signature"
        return {"url": f"{REPO}/releases/download/v{version}/{f.name}",
                "signature": base64.b64encode(signature.encode("utf-8")).decode(),
                "sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}

    windows, android = entry(setup), entry(apk)
    page = f"{REPO}/releases/tag/v{version}"
    platforms = {
        # Tauri 0.3.x asks for its installer kind first; the new Setup takes the NSIS build over.
        "windows-x86_64-nsis": windows, "windows-x86_64": windows,
        "android-aarch64": android, "android-armv7": android,
    }
    if program.exists():
        platforms["linux-x86_64"] = entry(program)
    feed = {
        "version": version,
        "notes": f"GuitarRemedy {version}: rebuilt as a native app.",
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "url": page,
        "platforms": platforms,
    }
    (OUT / "latest.json").write_text(json.dumps(feed, indent=2) + "\n", encoding="utf-8")
    print("ok  ", *sorted(f.name for f in OUT.iterdir()), sep="\n  ")


if __name__ == "__main__":
    main()
