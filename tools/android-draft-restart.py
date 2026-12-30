"""Exercise the installed debug APK across real process boundaries on a clean emulator.

Run after :app:assembleDebug with ANDROID_SERIAL set to a disposable emulator.
All accounts, requests and receipts here are synthetic. No production package
is installed, cleared or queried. This is separate from Gateway acceptance.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import xml.etree.ElementTree as ET
import uuid

PACKAGE = "com.cheers.android.debug"
APK = Path(__file__).resolve().parents[1] / "apps/android/app/build/outputs/apk/debug/app-debug.apk"
CHANNEL = str(uuid.uuid4())
MESSAGE = str(uuid.uuid4())
posts = []
lookups = []
committed = False


class Fixture(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.respond()

    def do_POST(self):
        self.respond()

    def respond(self):
        global committed
        path = self.path.split("?")[0]
        print(self.command, path, flush=True)
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        code = 200
        data = {}
        if path.endswith("/auth/login"):
            data = dict(status="authenticated", access_token="synthetic", refresh_token="fixture",
                        user_id="viewer", role="member", expires_in=3600)
        elif path.endswith("/workspaces/personal"):
            data = dict(workspace_id="home", name="Personal")
        elif path.endswith(("/workspaces", "/channels/dm", "/members", "/notifications")):
            data = []
        elif path.endswith("/channels"):
            data = [dict(channel_id=CHANNEL, name="Recovery")]
        elif path.endswith("/notification-preferences"):
            data = dict(channel_ids=[])
        elif path.startswith("/api/v2/"):
            if self.command == "POST":
                posts.append(body)
                code = 503
                data = dict(error=dict(code="UNAVAILABLE", message="Offline"))
            else:
                lookups.append(path.split("/")[-1])
                if committed:
                    data = dict(submission_id=lookups[-1], message_id=MESSAGE,
                                submission_status="COMMITTED", accepted_at="2026-12-28T00:00:00Z")
                else:
                    code = 503
                    data = dict(error=dict(code="UNAVAILABLE", message="Offline"))
        elif path.endswith("/messages/" + MESSAGE):
            data = dict(msg_id=MESSAGE, channel_id=CHANNEL, sender_id="viewer", content="Original", channel_seq=1)
        elif path.endswith("messages"):
            data = dict(messages=[])
        elif path == "/ws":
            code = 404
        payload = json.dumps(data).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def adb(*args, check=True):
    return subprocess.run(["adb", "-s", os.environ["ANDROID_SERIAL"], *args],
                          capture_output=True, text=True, check=check, timeout=30).stdout.strip()


def shell(*args):
    return adb("shell", *args)


def hierarchy():
    path = "/data/local/tmp/cheers-antriod.xml"
    shell("uiautomator", "dump", path)
    return shell("cat", path)


def find(label):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        dump = hierarchy()
        if "</hierarchy>" not in dump:
            continue
        tree = ET.fromstring(dump.split("</hierarchy>")[0] + "</hierarchy>")
        for node in tree.iter("node"):
            if node.get("package") != PACKAGE:
                continue
            if label in (node.get("text"), node.get("content-desc"), node.get("class")):
                return node
    print([n.get("text") for n in tree.iter("node") if n.get("package") == PACKAGE and n.get("text")])
    raise AssertionError(f"Missing UI element: {label}")


def tap(label):
    bounds = find(label).get("bounds")
    x, y, right, bottom = map(int, re.findall(r"\d+", bounds))
    shell("input", "tap", str((x + right) // 2), str((y + bottom) // 2))


def start():
    shell("am", "start", "-W", "-n", PACKAGE + "/com.cheers.android.MainActivity")


def run():
    global committed
    start()
    for field in ("Username or email", "Password"):
        tap(field)
        shell("input", "text", "fixture")
        shell("input", "keyevent", "BACK")
    tap("Sign in")
    tap("Recovery")
    tap("android.widget.EditText")
    shell("input", "text", "Original")
    tap("Send")
    find("Check send")
    tap("android.widget.EditText")
    shell("input", "keyevent", "KEYCODE_MOVE_END")
    shell("input", "text", "Later")
    find("OriginalLater")
    tap("Message options")
    tap("Context")
    tap("Plan")
    find("Plan ×")
    assert len(posts) == 1
    original = json.loads(posts[0])
    assert original["text"]["content"] == "Original"
    assert original["submission_id"] in lookups
    before = shell("pidof", PACKAGE)
    shell("input", "keyevent", "HOME")
    shell("am", "wait-for-broadcast-idle")
    # Signal only the verified debug PID under its own UID. am kill can
    # ignore recently foregrounded processes on newer Android versions.
    assert before.isdigit() and before == shell("pidof", PACKAGE)
    shell("run-as", PACKAGE, "kill", "-9", before)
    assert not adb("shell", "pidof", PACKAGE, check=False), "background process still alive"
    committed = True
    start()
    # Android may restore the detail route, or launch at Chats.
    if "text=\"Recovery\"" in hierarchy():
        tap("Recovery")
    find("Original")
    find("OriginalLater")
    find("Plan ×")
    after = shell("pidof", PACKAGE)
    assert before != after and len(posts) == 1 and len(lookups) > 1
    assert set(lookups) == {original["submission_id"]}
    print("Process recovery", before, after, original["submission_id"], MESSAGE, flush=True)
    shell("am", "force-stop", PACKAGE)
    start()
    tap("Recovery")
    find("OriginalLater")
    find("Plan ×")
    assert len(posts) == 1
    print("Full relaunch", shell("pidof", PACKAGE), "later draft and context retained, one POST")


if __name__ == "__main__":
    if not os.environ["ANDROID_SERIAL"].startswith("emulator-") or shell("getprop", "ro.kernel.qemu") != "1":
        raise RuntimeError("Requires a disposable emulator")
    if adb("shell", "pm", "path", PACKAGE, check=False):
        raise RuntimeError("Requires a fresh test application slot")
    with ThreadingHTTPServer(("127.0.0.1", 30080), Fixture) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        adb("install", str(APK))
        try:
            run()
        finally:
            adb("uninstall", PACKAGE)
