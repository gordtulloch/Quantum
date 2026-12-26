"""Quantum server manager: a web page on this computer to start and stop the server and choose
its drivers.

    python manager/app.py [--port 8624] [--no-browser]
"""

import argparse
import json
import secrets
import threading
import webbrowser

from flask import Flask, abort, jsonify, render_template, request

import quantum

DEFAULTS = {"port": 7624, "stop_with_page": False, "auto_start": False, "drivers": []}


def load_settings():
    try:
        saved = json.loads((quantum.config_dir() / "manager.json").read_text("utf-8"))
        return {k: saved[k] if type(saved.get(k)) is type(v) else v for k, v in DEFAULTS.items()}
    except (OSError, ValueError, AttributeError):
        return dict(DEFAULTS)


def save_settings(settings):
    folder = quantum.config_dir()
    folder.mkdir(parents=True, exist_ok=True)
    temporary = folder / "manager.tmp"
    temporary.write_text(json.dumps(settings, indent=2), "utf-8")
    temporary.replace(folder / "manager.json")


def create_app(web_port):
    app = Flask(__name__)
    settings = load_settings()
    server = quantum.Server(settings["port"])
    # One change at a time.
    lock = threading.Lock()
    # Proof that a request comes from our own page: another site can neither read the page nor
    # send this header.
    key = secrets.token_urlsafe(32)
    hosts = {f"127.0.0.1:{web_port}", f"localhost:{web_port}"}

    @app.before_request
    def guard():
        # A name made to resolve to this computer must not reach us.
        if request.host not in hosts:
            abort(403)
        if request.path.startswith("/api/") and not secrets.compare_digest(
                request.headers.get("X-Quantum-Manager", "").encode(), key.encode()):
            abort(403)

    @app.after_request
    def headers(response):
        response.headers["Content-Security-Policy"] = "default-src 'self'; frame-ancestors 'none'"
        response.headers["Cache-Control"] = "no-store"
        return response

    @app.errorhandler(quantum.ServerError)
    def failed(error):
        return jsonify(error=str(error)), 409

    @app.get("/")
    def page():
        return render_template("index.html", key=key)

    @app.get("/api/state")
    def state():
        status = server.status()
        running, log, next_line = [], [], 0
        if status:
            try:
                running = server.call("/drivers/running")
                after = request.args.get("after", 0, type=int)
                # A restarted server numbers its lines from the start again.
                if request.args.get("pid", type=int) != status["pid"]:
                    after = 0
                reply = server.call(f"/log?after={after}")
                log, next_line = reply["lines"], reply["next"]
            except quantum.ServerError:
                status = None
        try:
            available, problem = quantum.installed_drivers_cached(), None
        except quantum.ServerError as e:
            available, problem = [], str(e)
        return jsonify(status=status, running=running, log=log, next=next_line,
                       available=available, problem=problem, settings=settings)

    @app.post("/api/settings")
    def change_settings():
        body = request.get_json(silent=True) or {}
        with lock:
            port = body.get("port", settings["port"])
            if type(port) is not int or not 1024 <= port <= 65534:
                abort(400)
            if port != settings["port"]:
                if server.status():
                    raise quantum.ServerError("Stop the server before changing its port.")
                server.port = port
            settings["port"] = port
            for option in ("stop_with_page", "auto_start"):
                if type(body.get(option)) is bool:
                    settings[option] = body[option]
            save_settings(settings)
        return jsonify(settings)

    @app.post("/api/drivers")
    def change_drivers():
        """Remember the selection, and if the server is running, make it match."""
        wanted = (request.get_json(silent=True) or {}).get("drivers")
        known = {d["name"] for d in quantum.installed_drivers_cached()}
        if not isinstance(wanted, list) or not all(isinstance(n, str) and n in known for n in wanted):
            abort(400)
        with lock:
            settings["drivers"] = list(dict.fromkeys(wanted))
            save_settings(settings)
            if server.status():
                running = {d["name"] for d in server.call("/drivers/running")}
                for name in running - set(wanted):
                    server.call(f"/drivers/{name}", "DELETE", timeout=30)
                for name in settings["drivers"]:
                    if name not in running:
                        server.call(f"/drivers/{name}", "POST")
        return jsonify(settings)

    def start():
        with lock:
            known = {d["name"] for d in quantum.installed_drivers_cached()}
            server.start([n for n in settings["drivers"] if n in known], settings["stop_with_page"])

    @app.post("/api/server/start")
    def start_server():
        start()
        return jsonify(ok=True)

    @app.post("/api/server/stop")
    def stop_server():
        with lock:
            server.stop()
        return jsonify(ok=True)

    @app.post("/api/drivers/<name>/restart")
    def restart_driver(name):
        if name not in {d["name"] for d in quantum.installed_drivers_cached()}:
            abort(404)
        with lock:
            server.call(f"/drivers/{name}/restart", "POST", timeout=30)
        return jsonify(ok=True)

    if settings["auto_start"] and not server.status():
        try:
            start()
        except quantum.ServerError as e:
            print(f"Could not start the server: {e}")
    return app


def main():
    parser = argparse.ArgumentParser(description="Web manager for the Quantum server.")
    parser.add_argument("--port", type=int, default=8624, help="port of this web page")
    parser.add_argument("--no-browser", action="store_true", help="do not open a browser")
    args = parser.parse_args()
    app = create_app(args.port)
    address = f"http://127.0.0.1:{args.port}/"
    print(f"Quantum manager at {address} (Ctrl+C to leave)")
    if not args.no_browser:
        threading.Timer(1.0, webbrowser.open, (address,)).start()
    # This computer only.
    app.run(host="127.0.0.1", port=args.port, threaded=True)


if __name__ == "__main__":
    main()
