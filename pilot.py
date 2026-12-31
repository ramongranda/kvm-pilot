"""KVM Pilot: compare private routes and launch the GLKVM console."""
import concurrent.futures
import ipaddress
import json
import shutil
import ssl
import http.client
import statistics
import subprocess
import threading
import time
import urllib.request
from pathlib import Path

CONFIG = Path.home() / ".config/kvm-pilot/hosts.json"


CHOICE = CONFIG.with_name("choice.json")


def recall(path, hosts):
    try:
        value = json.loads(path.read_text())
        if value is True or (isinstance(value, str) and value in hosts):
            return value
    except (OSError, ValueError):
        pass
    return None


def remember(path, value):
    if value is None:
        path.unlink(missing_ok=True)
    else:
        path.write_text(json.dumps(value))


def probe(host):
    # Only probe the public login page. Chromium verifies TLS independently.
    context = ssl._create_unverified_context()
    samples = []
    for _ in range(3):
        start = time.monotonic()
        conn = http.client.HTTPSConnection(host, timeout=2, context=context)
        try:
            conn.request("GET", "/")
            response = conn.getresponse()
            if response.status == 200 and b"<title>GLKVM</title>" in response.read(65536):
                samples.append((time.monotonic() - start) * 1000)
        except (OSError, http.client.HTTPException):
            continue
        finally:
            conn.close()
    return len(samples), statistics.median(samples) if samples else None


def best(results):
    available = [k for k, (count, _) in results.items() if count]
    return min(available, key=lambda k: (-results[k][0], results[k][1]), default=None)


def diagnose(results):
    client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    data = dict(model="qwen2.5:3b", stream=False, prompt=(
        "En español, recomienda una ruta por número (desde 1) en 3 frases. Prioriza disponibilidad. "
        "Cada ruta indica éxitos de 3 intentos HTTPS y mediana en ms. "
        "No deduzcas la calidad del vídeo. " + json.dumps(list(results.values()))))
    req = urllib.request.Request("http://127.0.0.1:11434/api/generate",
                                 json.dumps(data).encode(), {"Content-Type": "application/json"})
    with client.open(req, timeout=60) as response:
        return json.load(response)["response"]


SERVICES = {"Tailscale": "tailscaled", "NetBird": "netbird", "ZeroTier": "zerotier-one"}


def ensure_service(name):
    unit = SERVICES[name]
    try:
        if subprocess.run(["systemctl", "is-active", "--quiet", unit]).returncode:
            subprocess.run(["systemctl", "start", unit], timeout=60, stdin=subprocess.DEVNULL)
    except (OSError, subprocess.TimeoutExpired):
        pass  # The endpoint may still be reachable via another service manager.


def main():
    import gi
    gi.require_version("Gtk", "4.0")
    from gi.repository import GLib, Gtk

    app = Gtk.Application(application_id="io.github.ramongranda.KvmPilot")

    def activate(application):
        if application.get_active_window():
            application.get_active_window().present()
            return
        win = Gtk.ApplicationWindow(application=application, title="KVM Pilot")
        win.set_default_size(480, 320)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        for side in ("top", "bottom", "start", "end"):
            getattr(box, "set_margin_" + side)(24)
        win.set_child(box)
        box.append(Gtk.Label(label="¿Por qué VPN quieres conectarte?", xalign=0, css_classes=["title-1"]))
        try:
            hosts = {name: str(ipaddress.IPv4Address(ip))
                     for name, ip in json.loads(CONFIG.read_text()).items()}
            if not hosts:
                raise ValueError()
        except (OSError, ValueError, AttributeError):
            box.append(Gtk.Label(label=f"Revisa {CONFIG}", wrap=True))
            win.present()
            return
        saved = recall(CHOICE, hosts)
        keep = Gtk.CheckButton(label="Recordar mi elección y conectar al iniciar")
        keep.set_active(saved is not None)
        box.append(keep)
        menu = Gtk.MenuButton(label="Cambiar conexión")
        popover = Gtk.Popover()
        options = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        popover.set_child(options)
        menu.set_popover(popover)
        header = Gtk.HeaderBar()
        header.pack_end(menu)
        win.set_titlebar(header)

        def forget(_):
            popover.popdown()
            keep.set_active(False)
            status.set_text("Elige una conexión para continuar.")

        def toggle(check):
            if not check.get_active():
                remember(CHOICE, None)

        keep.connect("toggled", toggle)
        for key in [*hosts, True, None]:
            item = Gtk.Button(label={True: "Automática", None: "Olvidar elección"}.get(key, key))
            if key is None:
                item.connect("clicked", forget)
            else:
                item.connect("clicked", lambda _, n=key: measure(n))
            options.append(item)
        results = {}
        buttons = {}
        status = Gtk.Label(xalign=0, wrap=True, max_width_chars=54, selectable=True)

        def launch(name):
            browser = shutil.which("chromium") or shutil.which("google-chrome")
            if browser:
                subprocess.Popen([browser, "--app=https://" + hosts[name]])
            else:
                status.set_text("Instala Chromium o Google Chrome.")

        for name in hosts:
            button = Gtk.Button(label=name)
            button.connect("clicked", lambda _, n=name: measure(n))
            buttons[name] = button
            box.append(button)
        row = Gtk.Box(spacing=8, homogeneous=True)
        box.append(row)
        refresh, auto, ai = [Gtk.Button(label=t) for t in
                             ("Solo medir", "Automática", "IA local")]
        auto.add_css_class("suggested-action")
        for button in (refresh, auto, ai):
            row.append(button)
        box.append(status)

        def done(measured, requested):
            menu.set_sensitive(True)
            keep.set_sensitive(True)
            results.clear()
            results.update(measured)
            for name, (count, ms) in results.items():
                detail = f"{ms:.1f} ms · {count}/3" if count else "Sin respuesta"
                buttons[name].set_label(f"{name}    {hosts[name]}    {detail}")
            choice = best(results)
            status.set_text(f"Recomendada por HTTPS · {choice}" if choice else "Sin conexión")
            for button in [auto, *buttons.values()]:
                button.set_sensitive(True)
            if requested and choice:
                if keep.get_active():
                    remember(CHOICE, requested)
                launch(choice)
            elif requested:
                status.set_text("GL-KVM no responde. Comprueba el acceso a la VPN o prueba otra ruta.")
            refresh.set_sensitive(True)
            ai.set_sensitive(True)

        def measure(requested):
            popover.popdown()
            for button in (refresh, auto, ai, menu, keep, *buttons.values()):
                button.set_sensitive(False)
            status.set_text("Comprobando GL-KVM…")
            targets = {requested: hosts[requested]} if requested in hosts else hosts

            def worker():
                if requested in SERVICES:
                    ensure_service(requested)
                with concurrent.futures.ThreadPoolExecutor(8) as pool:
                    measured = dict(zip(targets, pool.map(probe, targets.values())))
                GLib.idle_add(done, measured, requested)

            threading.Thread(target=worker, daemon=True).start()

        def explain(_):
            for button in (ai, refresh, auto, menu, *buttons.values()):
                button.set_sensitive(False)
            status.set_text("Consultando Ollama local…")

            def worker():
                try:
                    message = " · ".join(f"{i}. {n}" for i, n in enumerate(results, 1)) + "\n" + diagnose(results)
                except (OSError, ValueError, KeyError):
                    message = "Comprueba que Ollama está activo y dispone de qwen2.5:3b."
                GLib.idle_add(status.set_text, message)
                for button in (ai, refresh, auto, menu, *buttons.values()):
                    GLib.idle_add(button.set_sensitive, True)

            threading.Thread(target=worker, daemon=True).start()

        ai.set_tooltip_text("Envía solo métricas a Ollama en este equipo")
        ai.connect("clicked", explain)
        refresh.connect("clicked", lambda _: measure(None))
        auto.connect("clicked", lambda _: measure(True))
        win.present()
        ai.set_sensitive(False)
        status.set_text("Elige una VPN o deja que Automática compare las rutas disponibles.")

        if saved is not None:
            measure(saved)

    app.connect("activate", activate)
    app.run()


if __name__ == "__main__":
    main()
