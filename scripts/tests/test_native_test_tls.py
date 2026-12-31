import hashlib
from http.client import HTTPSConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import ipaddress
from pathlib import Path
import ssl
import subprocess
import threading
import unittest
from unittest.mock import patch
from urllib.parse import urlsplit

SPEC = importlib.util.spec_from_file_location("native_tls", Path(__file__).parents[2] / "tools/native-test-tls.py")
tls = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(tls)


class NativeTlsTests(unittest.TestCase):
    def test_only_explicit_private_interfaces_are_allowed(self):
        for value in ("10.1.2.3", "172.16.0.1", "192.168.1.2", "fd81:bc26:db45::2"):
            self.assertEqual(str(tls.private_address(value)), value)
        for value in ("0.0.0.0", "::", "127.0.0.1", "::1", "8.8.8.8", "example.com", "169.254.1.2"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                tls.private_address(value)

    def test_upstream_cannot_be_a_remote_gateway(self):
        for value in ("https://example.com", "http://10.1.2.3:1234", "http://127.0.0.1",
                      "http://user@127.0.0.1:1234", "http://127.0.0.1:1234/path"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                with tls.bridge(value, "10.1.2.3"):
                    self.fail("Invalid upstream must fail before certificate generation or bind")

    def test_capability_protects_real_tls_forwarding_and_preserves_response(self):
        seen = []

        class Upstream(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                seen.append((self.path, self.headers.get("Authorization"), self.rfile.read(int(self.headers['Content-Length']))))
                body = b'{"original":"receipt"}'
                self.send_response(201)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers(); self.wfile.write(body)

        server = ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
        worker = threading.Thread(target=server.serve_forever, daemon=True); worker.start()
        try:
            # Only this test substitutes the bind address; the public-interface
            # refusal is checked separately above. No LAN interface is touched.
            with patch.object(tls, "private_address", return_value=ipaddress.ip_address("127.0.0.1")):
                with tls.bridge(f"http://127.0.0.1:{server.server_port}", "test-only-loopback") as route:
                    root = urlsplit(route['gateway'])
                    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
                    context.check_hostname = False; context.verify_mode = ssl.CERT_NONE
                    connection = HTTPSConnection(root.hostname, root.port, context=context, timeout=5)
                    connection.connect()
                    leaf = connection.sock.getpeercert(binary_form=True)
                    self.assertEqual(hashlib.sha256(leaf).hexdigest(), route['tls_sha256'])
                    details = subprocess.check_output(["openssl", "x509", "-inform", "DER", "-noout", "-text"], input=leaf).decode()
                    self.assertIn("TLS Web Server Authentication", details)
                    self.assertIn("CA:FALSE", details)
                    connection.request("POST", root.path + "/api/v2/channels/test/messages", b"original bytes", {"Authorization": "Bearer synthetic"})
                    response = connection.getresponse()
                    self.assertEqual(response.status, 201)
                    self.assertEqual(response.read(), b'{"original":"receipt"}')
                    connection.close()
                    rejected = HTTPSConnection(root.hostname, root.port, context=context, timeout=5)
                    rejected.request("POST", "/wrong/api/v2/channels/test/messages", b"must not forward")
                    response = rejected.getresponse(); self.assertEqual(response.status, 404); response.read(); rejected.close()
                    self.assertEqual(seen, [("/api/v2/channels/test/messages", "Bearer synthetic", b"original bytes")])
        finally:
            server.shutdown(); server.server_close(); worker.join(timeout=5)


if __name__ == "__main__":
    unittest.main()
