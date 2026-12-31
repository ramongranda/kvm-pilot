// One poll from Rust. No page timer or ongoing motion after the caller stops.
({origin, run, start, interval, sweep, until}) => {
    if (location.origin !== origin || Date.now() >= until) return "stop";
    const box = document.getElementById("stream-box");
    const surface = box?.querySelector("#video-wrapper");
    const media = box?.querySelector("canvas,video");
    if (!surface || !media || document.querySelector("input[type=password]") ||
        document.pointerLockElement || !media.clientWidth || !media.clientHeight ||
        (media.tagName === "VIDEO" && media.readyState < 2)) return "missing";
    const now = performance.now();
    // This state lives in a WebKit isolated world, separate from the KVM page.
    let s = globalThis.pilotMotion;
    if (start) {
        s?.listeners.abort();
        s = globalThis.pilotMotion = {run, box, next: now + interval, manual: false,
            step: 0, held: false, listeners: new AbortController()};
        const activity = event => {
            if (!event.isTrusted) return;
            s.next = performance.now() + interval;
            s.manual = true;
            if (event.type.startsWith("pointer")) {
                s.held = !!event.buttons;
                const r = surface.getBoundingClientRect();
                const x = event.clientX - r.left, y = event.clientY - r.top;
                if (x >= 0 && x < r.width && y >= 0 && y < r.height)
                    s.anchor = [x / r.width, y / r.height];
            }
        };
        for (const type of ["pointermove","pointerdown","pointerup","pointercancel",
                            "keydown","keyup","wheel","touchstart","touchend"])
            document.addEventListener(type, activity,
                {capture:true, passive:true, signal:s.listeners.signal});
    }
    if (!s || s.run !== run || s.box !== box) return "stop";
    if (s.held || document.querySelector('[aria-modal=true],dialog[open]')) return "pause";
    if (now < s.next) return s.manual ? "pause" : "active";
    const r = surface.getBoundingClientRect();
    if (r.width < 32 || r.height < 32) return "missing";
    const [x,y] = s.anchor || [0.5,0.5];
    const phase = s.step * Math.PI / 4;
    const dx = x > 0.5 ? -2 : 2;
    const px = sweep ? r.width * (0.5 + 0.32 * Math.cos(phase)) : x * r.width + (s.step%2 ? 0 : dx);
    const py = sweep ? r.height * (0.5 + 0.28 * Math.sin(phase)) : y * r.height;
    const event = new MouseEvent("mousemove", {view:window, bubbles:true, cancelable:true,
        clientX:Math.round(r.left + px), clientY:Math.round(r.top + py), buttons:0});
    // GL-KVM's absolute mouse handler consumes the event with preventDefault().
    if (surface.dispatchEvent(event)) return "missing";
    s.next = now + interval;
    s.manual = false;
    s.step++;
    return "sent";
}
