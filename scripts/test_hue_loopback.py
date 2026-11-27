"""Exercise the Windows control helper against a disposable bridge on 127.0.0.1:443.

Uses a temporary CA and LOCALAPPDATA. No real bridge is contacted.
Requires Python 3, Windows PowerShell and Git for Windows.
"""
import hashlib
import json
import os
from pathlib import Path
import ssl
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

ROOT = Path(__file__).resolve().parents[1]
GIT = Path(os.environ["ProgramFiles"]) / "Git"
OPENSSL = GIT / "ucrt64/bin/openssl.exe"
if not OPENSSL.is_file():
    OPENSSL = GIT / "mingw64/bin/openssl.exe"
AREA = "00000000-0000-0000-0000-000000000001"
DEVICE = "00000000-0000-0000-0000-000000000002"
OWNER = "00000000-0000-0000-0000-000000000003"
EXTRA = "00000000-0000-0000-0000-000000000004"
LIGHT = "00000000-0000-0000-0000-000000000005"
NEW_AREA = "00000000-0000-0000-0000-000000000006"
WHITE_DEVICE = "00000000-0000-0000-0000-000000000007"
WHITE_LIGHT = "00000000-0000-0000-0000-000000000008"


class Bridge(BaseHTTPRequestHandler):
    button = False
    active = False
    created = False
    members = ["1"]
    ambient = {}
    get_count = 0
    post_count = 0
    padding = 0
    chunked = False

    def log_message(self, *_):
        pass

    def reply(self, payload, *, owner=None):
        data = json.dumps(payload).encode() + b" " * self.padding
        if self.chunked:
            self.protocol_version = "HTTP/1.1"
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Connection", "close")
        if self.chunked:
            self.send_header("Transfer-Encoding", "chunked")
        else:
            self.send_header("Content-Length", str(len(data)))
        if owner:
            self.send_header("hue-application-id", owner)
        self.end_headers()
        if self.chunked:
            self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n0\r\n\r\n")
        elif not self.padding:
            self.wfile.write(data)
        # In the oversized Content-Length test the client rejects the headers alone.

    def do_POST(self):
        Bridge.post_count += 1
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/api/test-user/groups":
            assert payload["type"] == "Entertainment" and payload["name"] == "Light Show"
            assert payload["lights"] == ["2"]
            Bridge.created = True
            return self.reply([{"success": {"id": "2"}}])
        assert self.path == "/api" and payload["generateclientkey"] is True
        if self.button:
            self.reply([{"success": {"username": "test-user", "clientkey": "af" * 16}}])
        else:
            self.reply([{"error": {"type": 101}}])

    def do_GET(self):
        Bridge.get_count += 1
        assert self.headers["hue-application-key"] == "test-user"
        if self.path == "/auth/v1":
            return self.reply({}, owner=OWNER)
        kind = self.path.split("/")[-1]
        area = {"id": AREA, "metadata": {"name": "Living room"}, "channels": [
            {"channel_id": i, "members": [{"service": {"rid": "service"}}]} for i in [0, 5]],
            "status": "active" if self.active else "inactive", "active_streamer": {"rid": OWNER}}
        area.update(id_v1="/groups/1", light_services=[{"rid": "light1"}])
        areas = [area]
        if self.created:
            areas.append({"id": NEW_AREA, "id_v1": "/groups/2", "metadata": {"name": "Light Show"}})
        data = {"device": [{"id": DEVICE, "metadata": {"name": "Strip"}}, {"id": EXTRA, "metadata": {"name": "Spot"}},
                           {"id": WHITE_DEVICE, "metadata": {"name": "White"}}],
                "light": [{"id": "light1", "owner": {"rid": DEVICE}, "id_v1": "/lights/1"},
                          {"id": LIGHT, "owner": {"rid": EXTRA}, "id_v1": "/lights/2", "dimming": {"brightness": 50}, "color": {"xy": {}}},
                          {"id": WHITE_LIGHT, "owner": {"rid": WHITE_DEVICE}, "id_v1": "/lights/3", "dimming": {"brightness": 50}}],
                "entertainment": [{"id": "service", "owner": {"rid": DEVICE}, "renderer": True}],
                "entertainment_configuration": areas, AREA: [area]}
        self.reply({"errors": [], "data": data[kind]})

    def do_PUT(self):
        assert self.headers["hue-application-key"] == "test-user"
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/api/test-user/groups/1":
            Bridge.members = payload["lights"]
            return self.reply([{"success": {"lights": self.members}}])
        if self.path in ("/clip/v2/resource/light/" + LIGHT, "/clip/v2/resource/light/" + WHITE_LIGHT):
            Bridge.ambient = payload
            return self.reply({"errors": [], "data": [{"rid": self.path.split("/")[-1]}]})
        assert self.path.endswith("/" + AREA)
        action = payload["action"]
        Bridge.active = action == "start"
        self.reply({"errors": [], "data": [{"rid": AREA}]})


def main():
    script = (ROOT / "src/hue/control.ps1").read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory() as name:
        tmp = Path(name)
        def openssl(*args):
            subprocess.run([OPENSSL, *args], cwd=tmp, check=True, capture_output=True)
        openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                "-keyout", "ca.key", "-out", "ca.pem", "-subj", "/CN=Local Hue Test",
                "-addext", "basicConstraints=critical,CA:TRUE")
        openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                "-keyout", "other.key", "-out", "other.pem", "-subj", "/CN=Other Test CA",
                "-addext", "basicConstraints=critical,CA:TRUE")
        openssl("req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", "leaf.key",
                "-out", "leaf.csr", "-subj", "/CN=001788fffe112233")
        openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey",
                "ca.key", "-CAcreateserial", "-days", "1", "-out", "leaf.pem")
        # Only the copy sent to the test subprocess trusts the disposable CAs.
        test_script = script
        for pin, filename in (
            ("F0BD8E6509E82F774D63BC009D5388C969FE3DCF7D6D541D6351B72B898D8ACF", "ca.pem"),
            ("D8B89448B2AF8E1676185AC07219EE9DCBC8F01C122A026A2A4B7B5CFE0328B8", "other.pem"),
        ):
            der = ssl.PEM_cert_to_DER_cert((tmp / filename).read_text(encoding="ascii"))
            assert test_script.count(pin) == 1
            test_script = test_script.replace(pin, hashlib.sha256(der).hexdigest().upper())
        with HTTPServer(("127.0.0.1", 443), Bridge) as server:
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(tmp / "leaf.pem", tmp / "leaf.key")
            server.socket = ctx.wrap_socket(server.socket, server_side=True)
            threading.Thread(target=server.serve_forever, daemon=True).start()
            def control(op, *, ok=True, language="en", argument=AREA, helper=test_script):
                env = dict(os.environ, LOCALAPPDATA=name, LIGHTSHOW_LANG=language, LS_HUE_IP="127.0.0.1",
                           LS_HUE_OP=op, LS_HUE_ZONE=argument)
                res = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                     "[Console]::InputEncoding=[Text.Encoding]::UTF8; & ([ScriptBlock]::Create([Console]::In.ReadToEnd()))"],
                     input=helper.encode("utf-8"), capture_output=True, env=env, timeout=30)
                assert (res.returncode == 0) == ok, (op, res.stderr.decode("utf-8", "replace"))
                return res.stdout.decode("utf-8") if ok else res.stderr.decode("utf-8")
            try:
                roots = tmp / "Lightshow" / "Hue" / "roots.pem"
                assert "roots.pem" in control("pair", ok=False)
                roots.parent.mkdir(parents=True, exist_ok=True)
                roots.write_bytes(b"invalid certificate data\n")
                assert "roots.pem" in control("pair", ok=False)
                trusted_ca = (tmp / "ca.pem").read_bytes()
                unrelated_ca = (tmp / "other.pem").read_bytes()
                roots.write_bytes(trusted_ca)
                assert "roots.pem" in control("pair", ok=False, helper=script)
                roots.write_bytes(unrelated_ca)
                control("pair", ok=False)
                assert Bridge.post_count == 0
                roots.write_bytes(unrelated_ca + trusted_ca)
                button_message = control("pair", ok=False)
                assert "round button" in button_message, button_message
                assert "bouton" in control("pair", ok=False, language="fr")
                Bridge.button = True
                control("pair")
                control("pair")
                assert "test-user".encode() not in (tmp/"Lightshow/Hue/127.0.0.1.dpapi").read_bytes()
                roots.write_bytes(unrelated_ca)
                control("zones", ok=False)
                assert Bridge.get_count == 0
                roots.write_bytes(trusted_ca)
                Bridge.padding = 4 * 1024 * 1024
                for Bridge.chunked in (False, True):
                    size_message = control("pair", ok=False)
                    assert "too large" in size_message, size_message
                Bridge.padding = 0
                Bridge.chunked = True
                inventory = control("zones")
                assert inventory.count("Strip") == 3
                assert f"A\t{EXTRA}\tSpot\t1\t1" in inventory.splitlines()
                assert f"A\t{WHITE_DEVICE}\tWhite\t0\t1" in inventory.splitlines()
                Bridge.chunked = False
                edit = dict(area=AREA, members=[DEVICE, EXTRA], original=[DEVICE])
                assert control("save_area", argument=json.dumps(edit)).strip() == AREA
                assert Bridge.members == ["1", "2"]
                control("save_area", argument=json.dumps(dict(edit, original=[])), ok=False)
                create = json.dumps(dict(area="", members=[EXTRA], original=[]))
                assert control("save_area", argument=create).strip() == NEW_AREA
                control("save_area", argument=create, ok=False)
                control("ambient", argument=json.dumps({EXTRA: [255, 0, 0]}))
                assert Bridge.ambient["on"]["on"] and Bridge.ambient["color"]["xy"]["x"] > 0.6
                control("ambient", argument=json.dumps({EXTRA: [0, 0, 0]}))
                assert not Bridge.ambient["on"]["on"]
                control("ambient", argument=json.dumps({WHITE_DEVICE: [128, 128, 128]}))
                assert "color" not in Bridge.ambient and abs(Bridge.ambient["dimming"]["brightness"] - 50.2) < 0.1
                control("start")
                assert Bridge.active
                assert "already in use" in control("start", ok=False)
                assert "utilisée" in control("start", ok=False, language="fr")
                control("stop")
                assert not Bridge.active
                print("OK: missing, malformed and untrusted local CA, multiple roots, button, HTTPS, DPAPI, zone mapping, start/busy/stop")
            finally:
                server.shutdown()


if __name__ == "__main__":
    main()
