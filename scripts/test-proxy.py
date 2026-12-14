"""Exercise the pinned Mihomo HTTP proxy using only ephemeral loopback sockets."""
import argparse
import http.client
import http.server
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
import time

from release import CORE, ROOT, prepare


class Origin(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/blazing-ci":
            self.send_error(404)
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"blazing-ci")


def exercise(resources):
    prepare(resources)
    binary = resources / "sidecar" / CORE
    with tempfile.TemporaryDirectory() as work, http.server.HTTPServer(("127.0.0.1", 0), Origin) as server:
        server.timeout = 20
        threading.Thread(target=server.handle_request, daemon=True).start()
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        config = Path(work) / "config.yaml"
        config.write_text(f"port: {port}\nallow-lan: false\nrules:\n  - MATCH,DIRECT\n")
        process = subprocess.Popen([binary, "-d", work, "-f", config], cwd=work)
        try:
            until = time.monotonic() + 15
            client = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            while True:
                if process.poll() is not None:
                    raise RuntimeError(f"Mihomo exited with {process.returncode}")
                try:
                    client.connect()
                    break
                except ConnectionRefusedError:
                    if time.monotonic() >= until:
                        raise
                    time.sleep(0.1)
            try:
                client.request("GET", f"http://127.0.0.1:{server.server_port}/blazing-ci")
                reply = client.getresponse()
                if reply.status != 200 or reply.read() != b"blazing-ci":
                    raise RuntimeError("Proxy returned an unexpected response")
            finally:
                client.close()
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        with socket.socket() as probe:
            probe.settimeout(1)
            if probe.connect_ex(("127.0.0.1", port)) == 0:
                raise RuntimeError("Proxy port still open after shutdown")
    print("Loopback proxy and shutdown OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--resources", type=Path, default=ROOT / "resources")
    exercise(parser.parse_args().resources.resolve())
