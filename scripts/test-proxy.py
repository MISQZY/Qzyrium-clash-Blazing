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
        body = b"blazing-ci"
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format, *args):
        return


def exercise(resources):
    prepare(resources)
    binary = resources / "sidecar" / CORE
    with tempfile.TemporaryDirectory() as work, http.server.ThreadingHTTPServer(("127.0.0.1", 0), Origin) as server:
        server_thread = threading.Thread(target=server.serve_forever, daemon=True)
        server_thread.start()
        try:
            with socket.socket() as reservation:
                reservation.bind(("127.0.0.1", 0))
                port = reservation.getsockname()[1]
            config = Path(work) / "config.yaml"
            config.write_text(f"port: {port}\nallow-lan: false\nrules:\n  - MATCH,DIRECT\n", encoding="utf-8")
            process = subprocess.Popen([binary, "-d", work, "-f", config], cwd=work)
            try:
                until = time.monotonic() + 20
                last_err = None
                while True:
                    if process.poll() is not None:
                        raise RuntimeError(f"Mihomo exited with {process.returncode}")
                    client = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                    try:
                        client.request(
                            "GET",
                            f"http://127.0.0.1:{server.server_port}/blazing-ci",
                            headers={"Connection": "close"},
                        )
                        reply = client.getresponse()
                        payload = reply.read()
                        if reply.status == 200 and payload == b"blazing-ci":
                            break
                        last_err = RuntimeError(
                            f"Proxy returned unexpected response: status={reply.status} body={payload!r}"
                        )
                    except (OSError, http.client.HTTPException) as err:
                        last_err = err
                    finally:
                        client.close()
                    if time.monotonic() >= until:
                        raise RuntimeError(f"Proxy did not serve expected response before timeout: {last_err}") from last_err
                    time.sleep(0.15)
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
            close_until = time.monotonic() + 2
            while True:
                with socket.socket() as probe:
                    probe.settimeout(1)
                    if probe.connect_ex(("127.0.0.1", port)) != 0:
                        break
                if time.monotonic() >= close_until:
                    raise RuntimeError("Proxy port still open after shutdown")
                time.sleep(0.1)
        finally:
            server.shutdown()
            server_thread.join(timeout=5)
    print("Loopback proxy and shutdown OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--resources", type=Path, default=ROOT / "resources")
    exercise(parser.parse_args().resources.resolve())
