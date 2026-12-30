#!/usr/bin/env python3
"""Temporary pinned HTTPS route to an owned loopback native-test fixture.

No system trust changes, public bind, shared-service ports or stored credentials.
Only the explicit RFC1918/ULA interface and a random capability path are exposed.
"""
from contextlib import contextmanager
import hashlib
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ipaddress
import os
from pathlib import Path
import secrets
import socket
import ssl
import subprocess
import tempfile
import threading
from urllib.parse import urlsplit


def private_address(value):
    address = ipaddress.ip_address(value)
    ranges = ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7")
    if not any(address in ipaddress.ip_network(network) for network in ranges):
        raise ValueError("Native TLS bind must be an explicit RFC1918 or ULA address")
    return address


@contextmanager
def bridge(upstream, bind):
    address = private_address(bind)
    source = urlsplit(upstream)
    if (source.scheme != "http" or source.hostname != "127.0.0.1" or not source.port
            or source.username or source.password or source.path not in ("", "/")
            or source.query or source.fragment):
        raise ValueError("Native TLS upstream must be the owned HTTP loopback origin")
    capability = "/" + secrets.token_hex(32)
    with tempfile.TemporaryDirectory(prefix="cheers-native-tls-") as temporary:
        folder = Path(temporary)
        key, certificate = folder / "key.pem", folder / "certificate.pem"
        subprocess.run([
            "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
            "-subj", "/CN=cheers-native-acceptance", "-addext", f"subjectAltName=IP:{address}",
            "-addext", "extendedKeyUsage=serverAuth", "-addext", "basicConstraints=critical,CA:FALSE",
            "-addext", "keyUsage=critical,digitalSignature,keyEncipherment",
            "-keyout", str(key), "-out", str(certificate),
        ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)
        os.chmod(key, 0o600)
        der = ssl.PEM_cert_to_DER_cert(certificate.read_text())
        pin = hashlib.sha256(der).hexdigest()

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *args):
                pass  # Capability paths and headers never enter console logs.

            def forward(self):
                if not self.path.startswith(capability + "/"):
                    self.send_error(404); return
                path = self.path[len(capability):]
                if not path.startswith(("/api/v1/", "/api/v2/", "/__native_test/")):
                    self.send_error(404); return
                try:
                    count = int(self.headers.get("Content-Length", "0"))
                except ValueError:
                    self.send_error(400); return
                if not 0 <= count <= 1024 * 1024 or self.headers.get("Transfer-Encoding"):
                    self.send_error(413); return
                body = self.rfile.read(count)
                headers = {name: value for name, value in self.headers.items()
                           if name.lower() not in ("host", "connection", "content-length", "transfer-encoding")}
                connection = HTTPConnection("127.0.0.1", source.port, timeout=30)
                try:
                    connection.request(self.command, path, body=body, headers=headers)
                    response = connection.getresponse()
                    data = response.read(1024 * 1024 + 1)
                    if len(data) > 1024 * 1024:
                        self.send_error(502); return
                    self.send_response(response.status)
                    self.send_header("Content-Type", response.getheader("Content-Type", "application/octet-stream"))
                    self.send_header("Content-Length", str(len(data)))
                    self.send_header("Connection", "close")
                    self.end_headers()
                    self.wfile.write(data)
                except (OSError, TimeoutError):
                    self.send_error(502)
                finally:
                    connection.close()
                    self.close_connection = True

            do_GET = forward
            do_POST = forward
            do_PUT = forward
            do_DELETE = forward

        class Server(ThreadingHTTPServer):
            address_family = socket.AF_INET6 if address.version == 6 else socket.AF_INET
            daemon_threads = True

            def get_request(self):
                connection, peer = super().get_request()
                connection.settimeout(10)
                try:
                    return context.wrap_socket(connection, server_side=True), peer
                except Exception:
                    connection.close()
                    raise

            def handle_error(self, request, client_address):
                pass  # A deliberately rejected certificate is expected in the pin test.

        server = Server((str(address), 0), Handler)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version = ssl.TLSVersion.TLSv1_2
        context.load_cert_chain(certificate, key)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        host = f"[{address}]" if address.version == 6 else str(address)
        try:
            yield {"gateway": f"https://{host}:{server.server_port}{capability}", "tls_sha256": pin}
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)
