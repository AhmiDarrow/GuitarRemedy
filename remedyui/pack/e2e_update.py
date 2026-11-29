"""A real self-update on this PC, with a test copy that cannot touch an installed GuitarRemedy:
its own name, installer id and folder, and no `[windows.replaces]` (which would take over the
installed 0.3.x). It builds the current version and a newer throwaway one, installs the first,
and checks that on its own it only offers the newer one from a local server: nothing installs
without a press of Install. Then it updates as that press would (`--install-update`: check
now, press Install) and checks Setup ran with no wizard and reopened the new version. It also
checks that a download which is not signed with the update key is refused.

  python pack/e2e_update.py        (from remedyui/; needs CARGO_REMEDY and REMEDY_UPDATE_KEY,
                                     a throwaway key is fine: then set GUITARREMEDY_TEST_PUBKEY)

With a throwaway key the test build must trust it: GUITARREMEDY_TEST_PUBKEY (the base64 line
of its .pub) is written into src/update.rs for the two test builds only, and put back after.
"""
import base64, functools, hashlib, http.server, json, os, pathlib, shutil, subprocess, threading, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORK = ROOT / "target" / "e2e"
NAME = "GuitarRemedy Test"
APP_ID = "{6A17A2DE-0000-4E2E-9A11-477569746172}"
INSTALL = pathlib.Path(os.environ["LOCALAPPDATA"]) / "Programs" / NAME
REAL = pathlib.Path(os.environ["LOCALAPPDATA"]) / "Programs" / "GuitarRemedy"
OLD_TAURI = pathlib.Path(os.environ["LOCALAPPDATA"]) / "GuitarRemedy"
PORT = 18767
SILENT = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/CURRENTUSER"]
PACKAGER = os.environ["CARGO_REMEDY"]
EXE = "GuitarRemedy.exe"


def snapshot(folder):
    if not folder.exists():
        return {}
    return {str(f.relative_to(folder)): (f.stat().st_size, f.stat().st_mtime_ns)
            for f in folder.rglob("*") if f.is_file()}


def build(version):
    """Packages the test identity at `version`, then puts the sources back."""
    manifest, lock, toml, update = ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "remedy.toml", ROOT / "src" / "update.rs"
    saved = {f: f.read_bytes() for f in (manifest, lock, toml, update)}
    try:
        text = manifest.read_text(encoding="utf-8")
        current = text.split('version = "', 1)[1].split('"', 1)[0]
        manifest.write_text(text.replace(f'version = "{current}"', f'version = "{version}"', 1), encoding="utf-8")
        config = toml.read_text(encoding="utf-8")
        config = config.replace('name = "GuitarRemedy"', f'name = "{NAME}"', 1)
        config = config.replace("[windows]\n", f'[windows]\napp_id = "{APP_ID}"\n', 1)
        # Never take over the real install from a test.
        start = config.index("[windows.replaces]")
        config = config[:start] + config[config.index("[android]"):]
        toml.write_text(config, encoding="utf-8")
        key = os.environ.get("GUITARREMEDY_TEST_PUBKEY")
        if key:
            code = update.read_text(encoding="utf-8")
            line = next(l for l in code.splitlines() if l.startswith("pub const PUBLIC_KEY"))
            update.write_text(code.replace(line, f'pub const PUBLIC_KEY: &str = "{key}";'), encoding="utf-8")
        subprocess.run([PACKAGER, "remedy", "package"], cwd=ROOT, check=True)
    finally:
        for f, data in saved.items():
            f.write_bytes(data)
    out = WORK / version
    out.mkdir(parents=True, exist_ok=True)
    for suffix in ("setup.exe", "setup.exe.sig"):
        name = f"{NAME}_{version}_x64-{suffix}"
        shutil.copy(ROOT / "target" / "remedy" / "dist" / name, out / name)
    return out / f"{NAME}_{version}_x64-setup.exe"


def running():
    script = ("Get-Process GuitarRemedy -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '"
              + str(INSTALL / EXE) + "' } | ForEach-Object { $_.Id }")
    out = subprocess.run(["pwsh", "-NoProfile", "-Command", script], capture_output=True, text=True).stdout
    return [int(line) for line in out.split() if line.strip().isdigit()]


def stop_test_copy():
    for pid in running():
        subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True)


def version_of(exe):
    script = f"(Get-Item -LiteralPath '{exe}').VersionInfo.ProductVersion"
    return subprocess.run(["pwsh", "-NoProfile", "-Command", script], capture_output=True, text=True).stdout.strip()


def wait(what, check, seconds=120):
    end = time.time() + seconds
    while time.time() < end:
        got = check()
        if got:
            return got
        time.sleep(1)
    raise AssertionError(f"never happened: {what}")


def feed(setup):
    """The same shape pack/latest_json.py writes, Tauri's NSIS entry included."""
    signature = pathlib.Path(str(setup) + ".sig").read_text(encoding="utf-8")
    entry = {"url": f"http://127.0.0.1:{PORT}/{setup.name}",
             "signature": base64.b64encode(signature.encode()).decode(),
             "sha256": hashlib.sha256(setup.read_bytes()).hexdigest(), "size": setup.stat().st_size}
    version = setup.name.split("_")[1]
    (setup.parent / "latest.json").write_text(json.dumps({
        "version": version, "pub_date": "2026-11-28T09:00:00Z",
        "platforms": {"windows-x86_64-nsis": entry, "windows-x86_64": entry}}))


def start(folder, *args):
    env = dict(os.environ, GUITARREMEDY_UPDATE_FEED=f"http://127.0.0.1:{PORT}/latest.json")
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(folder))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    subprocess.Popen([str(INSTALL / EXE), *args], env=env)
    return server


def main():
    assert not INSTALL.exists(), f"{INSTALL} already exists: remove the old test copy first"
    real_before, tauri_before = snapshot(REAL), snapshot(OLD_TAURI)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    old = build("1.0.0")
    new = build("1.0.1")
    server = None
    try:
        subprocess.run([str(old), *SILENT], check=True, timeout=180)
        wait("the first install", lambda: (INSTALL / EXE).exists())
        assert version_of(INSTALL / EXE) == "1.0.0"
        time.sleep(3)
        stop_test_copy()
        print("ok   installed 1.0.0 silently")

        bad = WORK / "bad"
        bad.mkdir()
        (bad / new.name).write_bytes(new.read_bytes() + b"changed")
        shutil.copy(str(new) + ".sig", bad / (new.name + ".sig"))
        feed(bad / new.name)
        server = start(bad, "--install-update")
        time.sleep(25)
        assert version_of(INSTALL / EXE) == "1.0.0", "a tampered download was installed"
        assert running(), "the app should still be running after refusing the download"
        server.shutdown()
        server.server_close()
        server = None
        stop_test_copy()
        print("ok   a tampered download is refused")

        # No press: the first check (20 s after start) finds 1.0.1 and only offers it.
        feed(new)
        server = start(new.parent)
        wait("the app starts", running, 30)
        time.sleep(45)
        assert version_of(INSTALL / EXE) == "1.0.0", "an update installed without a press"
        assert running(), "the app should still be running, offering the update"
        stop_test_copy()
        server.shutdown()
        server.server_close()
        print("ok   an update found is only offered: nothing installs without a press")

        server = start(new.parent, "--install-update")
        first = wait("the app starts", running, 30)[0]
        wait("1.0.1 installs", lambda: version_of(INSTALL / EXE) == "1.0.1", 150)
        again = wait("the new version starts", lambda: [p for p in running() if p != first], 90)
        time.sleep(5)
        assert running() == again[:1], f"expected one running copy: {running()}"
        print("ok   one press updated 1.0.0 to 1.0.1 silently, and the new version reopened")
    finally:
        if server:
            server.shutdown()
            server.server_close()
        stop_test_copy()
        uninstaller = INSTALL / "unins000.exe"
        if uninstaller.exists():
            subprocess.run([str(uninstaller), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], timeout=180)
            time.sleep(5)
        assert snapshot(REAL) == real_before, "the installed GuitarRemedy changed"
        assert snapshot(OLD_TAURI) == tauri_before, "the installed GuitarRemedy 0.3.x changed"
        print("ok   the installed GuitarRemedy is untouched; the test copy is removed" if not INSTALL.exists()
              else f"note: {INSTALL} is still there")


if __name__ == "__main__":
    main()
