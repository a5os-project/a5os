"""Loopback-only WebDAV fixture. All shared files live in memory."""
import argparse
from base64 import b64encode
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("address", type=Path)
parser.add_argument("--authenticated", action="store_true")
args = parser.parse_args()
AUTH = "Basic " + b64encode(b"harbor:seashell").decode()
files = {"/remote.txt": b"Harbor remote test\n"}


class Share(BaseHTTPRequestHandler):
    def parse_request(self):
        if not super().parse_request():
            return False
        if args.authenticated and self.headers.get("Authorization") != AUTH:
            self.send(401)
            return False
        return True

    def send(self, code, body=b"", mime="text/plain"):
        self.send_response(code)
        if code == 401:
            self.send_header("WWW-Authenticate", 'Basic realm="Harbor fixture"')
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        methods = "OPTIONS, PROPFIND, HEAD, GET"
        self.send_header("Allow", methods + (", PUT" if args.authenticated else ""))
        self.send_header("DAV", "1")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def do_OPTIONS(self):
        self.send(200)

    def do_GET(self):
        if self.path in files:
            self.send(200, files[self.path])
        else:
            self.send(404)

    do_HEAD = do_GET

    def do_PUT(self):
        if not args.authenticated or self.path != "/sample.txt":
            self.send(403)
            return
        size = int(self.headers.get("Content-Length", -1))
        if not 0 <= size <= 4096:
            self.send(411)
            return
        files[self.path] = self.rfile.read(size)
        self.send(201)

    def do_PROPFIND(self):
        if self.path != "/" and self.path not in files:
            self.send(404)
            return
        names = [self.path]
        if self.path == "/" and self.headers.get("Depth") != "0":
            names.extend(files)
        xml = '<?xml version="1.0"?><D:multistatus xmlns:D="DAV:">'
        for name in names:
            kind = "<D:collection/>" if name == "/" else ""
            xml += f"""<D:response><D:href>{name}</D:href><D:propstat><D:prop>
            <D:resourcetype>{kind}</D:resourcetype>
            <D:getcontenttype>text/plain</D:getcontenttype>
            <D:getcontentlength>{len(files.get(name, b""))}</D:getcontentlength>
            <D:getlastmodified>Tue, 01 Jan 2019 00:00:00 GMT</D:getlastmodified>
            </D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"""
        self.send(207, (xml + "</D:multistatus>").encode(), "application/xml")


with ThreadingHTTPServer(("127.0.0.1", 0), Share) as server:
    args.address.write_text(f"dav://127.0.0.1:{server.server_port}/")
    server.serve_forever()
