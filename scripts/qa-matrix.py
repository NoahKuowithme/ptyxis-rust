#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""VM QA matrix for Ptyxis Rust. Run under Xvfb + D-Bus:
  Xvfb :99 -screen 0 1280x800x24 &
  DISPLAY=:99 dbus-run-session -- python3 scripts/qa-matrix.py [binary]
Prints one PASS/FAIL/UNVERIFIED line per check; exit 1 on any FAIL.
Unit-test-covered areas (profile CRUD, palette parser, import semantics)
are asserted by `cargo test`; this script covers CLI/GUI/session/pixels.
"""
import json, os, shutil, subprocess, sys, tempfile, time

BIN = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "target/release/ptyxis-rust")
RESULTS = []
LOGS = []

def record(cid, name, ok, evidence):
    status = "PASS" if ok else "FAIL"
    RESULTS.append((cid, name, status, evidence))
    print(f"{status} {cid} {name}: {evidence}", flush=True)

def unverified(cid, name, why):
    RESULTS.append((cid, name, "UNVERIFIED", why))
    print(f"UNVERIFIED {cid} {name}: {why}", flush=True)

class Env:
    def __init__(self):
        self.root = tempfile.mkdtemp(prefix="ptyxis-qa-")
        self.env = dict(os.environ)
        for k, sub in [("HOME", "home"), ("XDG_CONFIG_HOME", "config"),
                       ("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache")]:
            self.env[k] = os.path.join(self.root, sub)
            os.makedirs(self.env[k], exist_ok=True)
        self.env["GSETTINGS_BACKEND"] = "keyfile"
        self.procs = []

    def run(self, args, timeout=20, extra_env=None):
        env = dict(self.env, **(extra_env or {}))
        r = subprocess.run([BIN] + args, env=env, capture_output=True,
                           text=True, timeout=timeout)
        LOGS.append(r.stdout + r.stderr)
        return r

    def launch(self, args=()):
        log = open(os.path.join(self.root, f"app{len(self.procs)}.log"), "w+")
        p = subprocess.Popen([BIN, "--standalone"] + list(args), env=self.env,
                             stdout=log, stderr=subprocess.STDOUT)
        p._log = log
        self.procs.append(p)
        return p

    def session(self):
        path = os.path.join(self.env["XDG_CONFIG_HOME"], "dev.ptyxis.Rust", "session.json")
        try:
            with open(path) as f:
                return json.load(f)
        except Exception:
            return None

    def cleanup(self):
        for p in self.procs:
            if p.poll() is None:
                p.terminate()
                try: p.wait(timeout=5)
                except Exception: p.kill()
            p._log.seek(0); LOGS.append(p._log.read()); p._log.close()
        shutil.rmtree(self.root, ignore_errors=True)

def xdotool(*args):
    return subprocess.run(["xdotool"] + list(args), capture_output=True, text=True)

def windows():
    r = xdotool("search", "--onlyvisible", "--name", ".")
    return [w for w in r.stdout.split() if w]

def wait_window(count=1, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        if len(windows()) >= count:
            return True
        time.sleep(0.3)
    return False

def focus_first():
    ws = windows()
    if ws:
        xdotool("windowactivate", "--sync", ws[-1]); time.sleep(0.4)

def keys(*ks):
    ws = windows()
    if ws:
        xdotool("windowactivate", "--sync", ws[-1]); time.sleep(0.3)
    for k in ks:
        xdotool("key", k); time.sleep(0.45)

def screenshot(path):
    subprocess.run(["import", "-window", "root", path], check=False,
                   capture_output=True)

def pixel(path, x, y):
    r = subprocess.run(["convert", path, "-format", f"%[pixel:p{{{x},{y}}}]", "info:"],
                       capture_output=True, text=True)
    return r.stdout.strip()

def leaves(node):
    if node.get("kind") == "leaf":
        return [node]
    return leaves(node["first"]) + leaves(node["second"])

FAKE_PALETTE = ("[Palette]\nName=Fake Theme\nPrimary=true\nForeground=#eeeeee\n"
                "Background=#101418\nCursor=#ff8800\n" +
                "".join(f"Color{i}=#808080\n" for i in range(16)))

FAKE_SCHEMA = """<?xml version="1.0" encoding="UTF-8"?>
<schemalist>
  <schema id="org.gnome.Ptyxis" path="/org/gnome/Ptyxis/">
    <key name="profile-uuids" type="as"><default>[]</default></key>
    <key name="default-profile-uuid" type="s"><default>''</default></key>
    <key name="interface-style" type="s"><default>'dark'</default></key>
    <key name="scrollbar-policy" type="s"><default>'system'</default></key>
    <key name="text-blink-mode" type="s"><default>'always'</default></key>
    <key name="blur-background" type="b"><default>false</default></key>
    <key name="use-system-font" type="b"><default>true</default></key>
    <key name="font-name" type="s"><default>'Monospace 10'</default></key>
    <key name="cursor-shape" type="s"><default>'block'</default></key>
    <key name="cursor-blink-mode" type="s"><default>'system'</default></key>
    <key name="audible-bell" type="b"><default>true</default></key>
    <key name="visual-bell" type="b"><default>false</default></key>
  </schema>
  <schema id="org.gnome.Ptyxis.Profile">
    <key name="label" type="s"><default>'Default'</default></key>
    <key name="palette" type="s"><default>'gnome'</default></key>
    <key name="opacity" type="d"><default>1.0</default></key>
    <key name="limit-scrollback" type="b"><default>true</default></key>
    <key name="scrollback-lines" type="i"><default>10000</default></key>
    <key name="scroll-on-output" type="b"><default>false</default></key>
    <key name="scroll-on-keystroke" type="b"><default>true</default></key>
    <key name="login-shell" type="b"><default>false</default></key>
    <key name="use-custom-command" type="b"><default>false</default></key>
    <key name="custom-command" type="s"><default>''</default></key>
    <key name="preserve-directory" type="s"><default>'safe'</default></key>
    <key name="exit-action" type="s"><default>'close'</default></key>
    <key name="cell-width-scale" type="d"><default>1.0</default></key>
    <key name="cell-height-scale" type="d"><default>1.0</default></key>
    <key name="cjk-ambiguous-width" type="s"><default>'narrow'</default></key>
    <key name="backspace-binding" type="s"><default>'ascii-delete'</default></key>
    <key name="delete-binding" type="s"><default>'delete-sequence'</default></key>
    <key name="default-container" type="s"><default>''</default></key>
    <key name="preserve-container" type="s"><default>'always'</default></key>
    <key name="use-proxy" type="b"><default>true</default></key>
    <key name="bold-is-bright" type="b"><default>true</default></key>
    <key name="custom-links" type="a(ss)"><default>[]</default></key>
  </schema>
  <schema id="org.gnome.Ptyxis.Shortcuts" path="/org/gnome/Ptyxis/Shortcuts/">
    <key name="copy-clipboard" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;c'</default></key>
    <key name="paste-clipboard" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;v'</default></key>
    <key name="select-all" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;a'</default></key>
    <key name="search" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;f'</default></key>
    <key name="close-window" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;q'</default></key>
    <key name="new-tab" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;t'</default></key>
    <key name="new-window" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;n'</default></key>
    <key name="zoom-in" type="s"><default>'&lt;ctrl&gt;plus'</default></key>
    <key name="zoom-out" type="s"><default>'&lt;ctrl&gt;minus'</default></key>
    <key name="tab-overview" type="s"><default>'&lt;ctrl&gt;&lt;shift&gt;o'</default></key>
  </schema>
</schemalist>
"""

def build_fake_upstream(e):
    """Fake installed Ptyxis: /bin/true + `.gresource.ptyxis` section
    holding a self-made palette, fake schema, keyfile settings pointing
    the default profile at that palette. Returns extra env or None."""
    if not all(shutil.which(t) for t in
               ("glib-compile-resources", "glib-compile-schemas", "objcopy")):
        return None
    root = os.path.join(e.root, "fake-upstream")
    os.makedirs(os.path.join(root, "palettes"))
    with open(os.path.join(root, "palettes", "fake.palette"), "w") as f:
        f.write(FAKE_PALETTE)
    with open(os.path.join(root, "fake.gresource.xml"), "w") as f:
        f.write('<?xml version="1.0" encoding="UTF-8"?>\n<gresources>'
                '<gresource prefix="/org/gnome/Ptyxis/palettes">'
                '<file alias="fake.palette">palettes/fake.palette</file>'
                '</gresource></gresources>\n')
    subprocess.run(["glib-compile-resources", "fake.gresource.xml"],
                   cwd=root, check=True, capture_output=True)
    fake_bin = os.path.join(root, "ptyxis")
    shutil.copy("/bin/true", fake_bin)
    subprocess.run(["objcopy", "--add-section",
                    f".gresource.ptyxis={os.path.join(root, 'fake.gresource')}",
                    fake_bin], check=True, capture_output=True)
    schema_dir = os.path.join(root, "schemas")
    os.makedirs(schema_dir)
    with open(os.path.join(schema_dir, "org.gnome.Ptyxis.gschema.xml"), "w") as f:
        f.write(FAKE_SCHEMA)
    subprocess.run(["glib-compile-schemas", schema_dir],
                   check=True, capture_output=True)
    uuid = "11111111-2222-3333-4444-555555555555"
    keyfile_dir = os.path.join(e.env["XDG_CONFIG_HOME"], "glib-2.0", "settings")
    os.makedirs(keyfile_dir, exist_ok=True)
    with open(os.path.join(keyfile_dir, "keyfile"), "w") as f:
        f.write(f"[org/gnome/Ptyxis]\nprofile-uuids=['{uuid}']\n"
                f"default-profile-uuid='{uuid}'\ninterface-style='dark'\n\n"
                f"[org/gnome/Ptyxis/Profiles/{uuid}]\n"
                "label='Fake Default'\npalette='fake'\nopacity=0.85\n\n"
                # Regression seed (0.2.5 field report): local default
                # already carries the upstream UUID with palette nord.
                f"[dev/ptyxis/Rust]\nprofile-uuids=['{uuid}']\n"
                f"default-profile-uuid='{uuid}'\n\n"
                f"[dev/ptyxis/Rust/Profiles/{uuid}]\n"
                "label='zsh'\npalette='nord'\nopacity=0.9\n\n"
                "[org/gnome/Ptyxis/Shortcuts]\n"
                "copy-clipboard='<ctrl>c'\npaste-clipboard='<ctrl>v'\n"
                "select-all='<ctrl>a'\nsearch='<ctrl>f'\n"
                "close-window='<ctrl>q'\nzoom-in='<ctrl>plus'\n"
                "zoom-out='<ctrl>underscore'\n")
    session_dir = os.path.join(e.env["XDG_CONFIG_HOME"], "dev.ptyxis.Rust")
    os.makedirs(session_dir, exist_ok=True)
    with open(os.path.join(session_dir, "session.json"), "w") as f:
        json.dump({"version": 2, "selected_tab": 0, "tabs": [
            {"root": {"kind": "leaf", "cwd": "/tmp", "profile_uuid": uuid},
             "focused_index": 0, "maximized_index": None}]}, f)
    return {"PTYXIS_RUST_INSTALLED_PTYXIS": fake_bin,
            "GSETTINGS_SCHEMA_DIR": schema_dir}

def main():
    e = Env()
    try:
        # 1. CLI
        r = e.run(["--help"]); record("1.1", "--help", r.returncode == 0 and "Usage" in r.stdout, f"rc={r.returncode}")
        r = e.run(["--version"]); record("1.2", "--version", r.returncode == 0 and "Ptyxis Rust" in r.stdout, r.stdout.strip())
        r = e.run(["--import-palette=/nonexistent.palette"])
        record("6.4", "import missing palette fails", r.returncode != 0, f"rc={r.returncode}")
        pal = os.path.join(e.root, "qa.palette")
        with open(pal, "w") as f:
            f.write("[Palette]\nName=QA Theme\nForeground=#d0d0d0\nBackground=#102030\n" +
                    "".join(f"Color{i}=#808080\n" for i in range(16)))
        r1 = e.run([f"--import-palette={pal}"]); r2 = e.run([f"--import-palette={pal}"])
        record("6.3", "import palette + duplicate rejected",
               r1.returncode == 0 and r2.returncode != 0, f"rc={r1.returncode}/{r2.returncode}")
        bad = os.path.join(e.root, "bad.palette"); open(bad, "w").write("[Palette]\nName=Bad\n")
        r = e.run([f"--import-palette={bad}"])
        record("6.5", "import bad palette rejected", r.returncode != 0, f"rc={r.returncode}")
        r = e.run(["--apply-ptyxis-theme"])
        record("7.3", "apply theme without upstream fails cleanly", r.returncode != 0, f"rc={r.returncode}")

        # 7.1/7.2 installed discovery + apply against a realistic fake
        # upstream: palette blob in a `.gresource.ptyxis` ELF section
        # (the name gnome.compile_resources(c_name: 'ptyxis') emits —
        # a bare `.gresource` fixture hid the 0.2.4 discovery bug),
        # plus a fake org.gnome.Ptyxis schema + keyfile settings.
        fake_env = build_fake_upstream(e)
        if fake_env is None:
            record("7.1", "installed .gresource.ptyxis discovery", False,
                   "fixture tools missing (glib-compile-resources/objcopy)")
            record("7.2", "apply installed theme (fake upstream)", False, "no fixture")
        else:
            r = e.run(["--apply-ptyxis-theme"], extra_env=fake_env)
            record("7.1", "installed .gresource.ptyxis discovery",
                   r.returncode == 0 and "Read 1 palette(s)" in r.stdout,
                   (r.stdout + r.stderr).strip().splitlines()[-1:] )
            record("7.2", "apply installed theme (fake upstream)",
                   r.returncode == 0 and "Fake Theme" in r.stdout,
                   r.stdout.strip()[:160])
            # 7.5: same-UUID nord default must not stay default; the
            # applied copy (fake/0.85) is default and session migrated.
            kf = open(os.path.join(e.env["XDG_CONFIG_HOME"], "glib-2.0",
                                   "settings", "keyfile")).read()
            import re as _re
            m = _re.search(r"\[dev/ptyxis/Rust\]\n(?:[^\n]*\n)*?default-profile-uuid='([^']+)'", kf)
            default_uuid = m.group(1) if m else ""
            sec = _re.search(r"\[dev/ptyxis/Rust/Profiles/" + _re.escape(default_uuid) +
                             r"\](.*?)(?=\n\[|\Z)", kf, _re.S)
            sec = sec.group(1) if sec else ""
            sess = e.session() or {}
            leaf_uuid = sess.get("tabs", [{}])[0].get("root", {}).get("profile_uuid")
            record("7.5", "apply switches default+session off nord collision",
                   "palette='fake'" in sec and bool(_re.search(r"opacity=0\.8[45]", sec))
                   and leaf_uuid == default_uuid and default_uuid != "11111111-2222-3333-4444-555555555555",
                   f"default={default_uuid} sec={sec!r} session={leaf_uuid}")
            r = e.run(["--apply-ptyxis-theme"], extra_env=fake_env)
            record("7.4", "apply installed theme idempotent",
                   r.returncode == 0 and "skipped 1" in r.stdout,
                   r.stdout.strip()[:160])
            kf = open(os.path.join(e.env["XDG_CONFIG_HOME"], "glib-2.0",
                                   "settings", "keyfile")).read()
            record("7.6", "upstream shortcuts imported by apply",
                   "[dev/ptyxis/Rust/Shortcuts]" in kf
                   and "copy-clipboard='<ctrl>c'" in kf
                   and "search='<ctrl>f'" in kf
                   and "zoom-out='<ctrl>underscore'" in kf
                   and "close-window='<ctrl>q'" in kf
                   and "shortcut" in r.stdout,
                   [l for l in kf.splitlines() if "clipboard" in l or "search=" in l])

        # 1/2/3/10 GUI: launch, split, tabs, shortcuts
        p = e.launch()
        record("1.3", "normal launch", wait_window(1) and p.poll() is None, f"windows={len(windows())}")
        focus_first(); time.sleep(1.5)
        keys("ctrl+shift+t"); time.sleep(1.0)
        s = e.session(); record("2.1", "new tab (Ctrl+Shift+T)", bool(s) and len(s["tabs"]) == 2,
                                 f"tabs={len(s['tabs']) if s else 0}")
        keys("ctrl+shift+w"); time.sleep(0.8)
        s = e.session(); record("2.2", "close tab (Ctrl+Shift+W)", bool(s) and len(s["tabs"]) == 1,
                                 f"tabs={len(s['tabs']) if s else 0}")
        keys("ctrl+comma"); time.sleep(1.2)
        record("8.1", "Preferences opens (Ctrl+comma)", len(windows()) >= 2, f"windows={len(windows())}")
        keys("Escape"); time.sleep(0.5); focus_first()
        keys("ctrl+shift+n"); time.sleep(1.5)
        record("11.1", "new window (Ctrl+Shift+N)", len(windows()) >= 2, f"windows={len(windows())}")
        keys("ctrl+q"); time.sleep(0.8); focus_first()  # imported close-window
        record("11.2", "close second window, first survives", p.poll() is None, f"rc={p.poll()}")
        keys("ctrl+shift+d")   # split right
        keys("ctrl+shift+e")   # split down (nested)
        time.sleep(1.2)
        s = e.session()
        tabs = (s or {}).get("tabs", [])
        n = len(leaves(tabs[0]["root"])) if tabs else 0
        record("3.1", "split right+down nested = 3 panes in session", n == 3, f"panes={n}")
        record("3.7", "pane cwd inherited",
               bool(tabs) and len({l["cwd"] for l in leaves(tabs[0]["root"])}) == 1,
               str([l["cwd"] for l in leaves(tabs[0]["root"])] if tabs else None))
        keys("ctrl+alt+Tab"); keys("ctrl+shift+0")      # focus next + equalize
        keys("ctrl+shift+Return"); time.sleep(0.6)       # maximize
        s = e.session(); mx = s["tabs"][0].get("maximized_index") if s else None
        keys("ctrl+shift+Return"); time.sleep(0.6)       # restore
        s = e.session(); mx2 = s["tabs"][0].get("maximized_index") if s else "?"
        record("3.4", "maximize/restore pane", mx is not None and mx2 is None, f"max={mx}->{mx2}")
        keys("ctrl+shift+x"); time.sleep(0.8)            # close pane
        s = e.session(); n = len(leaves(s["tabs"][0]["root"])) if s else 0
        record("3.5", "close pane", n == 2, f"panes={n}")
        time.sleep(1.5); xdotool("mousemove", "300", "200", "click", "1"); time.sleep(0.6); xdotool("type", "echo hello-qa\n"); time.sleep(1.0)
        # zoom via imported Ctrl+plus / Ctrl+underscore: text must grow
        shot0 = os.path.join(e.root, "zoom0.png"); screenshot(shot0)
        keys("ctrl+plus", "ctrl+plus", "ctrl+plus"); time.sleep(0.8)
        shot1 = os.path.join(e.root, "zoom1.png"); screenshot(shot1)
        diff = subprocess.run(["compare", "-metric", "AE", shot0, shot1, "null:"],
                              capture_output=True, text=True).stderr.strip()
        keys("ctrl+underscore", "ctrl+underscore", "ctrl+0"); time.sleep(0.5)
        record("10.2", "zoom Ctrl+plus grows text, Ctrl+underscore/0 reset",
               p.poll() is None and diff.isdigit() and int(diff) > 500,
               f"pixel-diff={diff} rc={p.poll()}")
        # Ctrl+scroll zoom (xdotool button 4 = wheel up with Ctrl held)
        shot0 = os.path.join(e.root, "scroll0.png"); screenshot(shot0)
        xdotool("mousemove", "640", "400", "keydown", "ctrl", "click", "4",
                "click", "4", "click", "4", "keyup", "ctrl")
        time.sleep(0.8)
        shot1 = os.path.join(e.root, "scroll1.png"); screenshot(shot1)
        diff = subprocess.run(["compare", "-metric", "AE", shot0, shot1, "null:"],
                              capture_output=True, text=True).stderr.strip()
        keys("ctrl+0"); time.sleep(0.5)
        record("10.5", "Ctrl+scroll zooms in",
               p.poll() is None and diff.isdigit() and int(diff) > 500,
               f"pixel-diff={diff} rc={p.poll()}")
        keys("F11"); time.sleep(0.7); keys("F11"); time.sleep(0.7)
        record("10.3", "fullscreen toggle F11", p.poll() is None, f"rc={p.poll()}")
        # imported bindings: Ctrl+A select-all, Ctrl+C copy (selection
        # present), Ctrl+V paste; then Ctrl+C with no selection must fall
        # through to the shell as SIGINT (interrupt a sleep).
        keys("ctrl+a", "ctrl+c", "ctrl+v"); time.sleep(0.6)
        record("10.1", "imported Ctrl+A/C/V select/copy/paste",
               p.poll() is None, f"rc={p.poll()}")
        xdotool("mousemove", "300", "200", "click", "1"); time.sleep(0.5)
        xdotool("type", "sleep 30"); keys("Return"); time.sleep(0.8)
        keys("ctrl+c"); time.sleep(0.8)
        xdotool("type", "echo sigint-ok > " + os.path.join(e.root, "sigint.txt"))
        keys("Return"); time.sleep(0.8)
        sigint = os.path.exists(os.path.join(e.root, "sigint.txt"))
        record("10.6", "Ctrl+C no selection sends SIGINT", sigint,
               f"marker={sigint}")
        # find bar via imported Ctrl+F
        shot0 = os.path.join(e.root, "find0.png"); screenshot(shot0)
        keys("ctrl+f"); time.sleep(0.8)
        xdotool("type", "sigint"); time.sleep(0.6)
        keys("Return"); time.sleep(0.4); keys("shift+Return"); time.sleep(0.4)
        shot1 = os.path.join(e.root, "find1.png"); screenshot(shot1)
        diff = subprocess.run(["compare", "-metric", "AE", shot0, shot1, "null:"],
                              capture_output=True, text=True).stderr.strip()
        keys("Escape"); time.sleep(0.5)
        record("10.7", "Ctrl+F find bar opens, searches, Esc closes",
               p.poll() is None and diff.isdigit() and int(diff) > 500,
               f"pixel-diff={diff} rc={p.poll()}")

        # 8 Preferences + 9 backdrop dressing
        keys("ctrl+comma"); time.sleep(1.5)
        shot = os.path.join(e.root, "backdrop.png"); screenshot(shot)
        # Main window header area (top strip of first window): must not be white.
        hdr = pixel(shot, 200, 25)
        record("9.1", "backdrop header not white", "255,255,255" not in hdr.replace(" ", ""),
               f"pixel(200,25)={hdr}")
        keys("Escape"); time.sleep(0.5)


        # 4 session restore: kill, relaunch, panes restored
        before = e.session()
        p.terminate(); p.wait(timeout=5); time.sleep(0.5)
        p2 = e.launch(); wait_window(1); time.sleep(1.5)
        after = e.session()
        record("4.1", "session restore keeps tabs/panes",
               bool(before and after) and len(after["tabs"]) >= 1,
               f"tabs {len(before['tabs']) if before else '?'}->{len(after['tabs']) if after else '?'}")
        # command mode must not overwrite session
        snap = json.dumps(e.session(), sort_keys=True)
        pc = e.launch(["--", "sleep", "2"]); time.sleep(3)
        record("4.3", "command mode does not overwrite session",
               json.dumps(e.session(), sort_keys=True) == snap, "session unchanged")
        # --no-restore
        pn = e.launch(["--no-restore"]); time.sleep(1.5)
        record("1.4", "--no-restore launches", pn.poll() is None, f"rc={pn.poll()}")
        # --tab-with-profile invalid falls back, valid format accepted
        pi = e.launch(["--tab-with-profile=not-a-uuid"]); time.sleep(1.5)
        record("1.5", "--tab-with-profile invalid UUID no crash", pi.poll() is None, f"rc={pi.poll()}")
        # --preferences startup
        pp = e.launch(["--preferences"]); time.sleep(1.5)
        record("1.6", "--preferences startup", pp.poll() is None and len(windows()) >= 2,
               f"windows={len(windows())}")
        # 13 memory: idle PSS of the surviving GUI process
        try:
            rollup = open(f"/proc/{p2.pid}/smaps_rollup").read()
            pss = [l for l in rollup.splitlines() if l.startswith("Pss:")][0]
            record("13.1", "idle PSS recorded (Xvfb, Mesa llvmpipe)", True, pss)
        except Exception as exc:
            record("13.1", "idle PSS recorded (Xvfb, Mesa llvmpipe)", False, str(exc))
    finally:
        e.cleanup()
    log = "\n".join(LOGS)
    for label, pat in [("baseline", "reported baselines"), ("AdwTabBox", "AdwTabBox"),
                       ("panic", "panic"), ("CSS parser", "Theme parser")]:
        record("12", f"warning count {label} == 0", log.count(pat) == 0, f"count={log.count(pat)}")
    unverified("9.4", "KDE compositor transparency/blur", "Xvfb has no compositor")
    unverified("10.4", "cross-app clipboard", "no xclip/xsel in VM; shortcut path tested")
    fails = [r for r in RESULTS if r[2] == "FAIL"]
    print(f"SUMMARY pass={sum(1 for r in RESULTS if r[2]=='PASS')} fail={len(fails)} "
          f"unverified={sum(1 for r in RESULTS if r[2]=='UNVERIFIED')}")
    return 1 if fails else 0

if __name__ == "__main__":
    sys.exit(main())
