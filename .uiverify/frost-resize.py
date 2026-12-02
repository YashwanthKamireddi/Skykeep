#!/usr/bin/env python3
"""
A frosted window resized never shows the desktop through itself.

Skykeep's window on Linux, as tao and wry make it see-through (frost.rs): a GTK window with an
RGBA visual whose own draw fills it with the window's colour, and a WebKitGTK view over it with
a clear background. The page asks for the window's colour through `window_tint` (lib/tint.ts),
answered here as main.rs answers it:

    before   the window left clear while frosted, the page painting its own tint (0.1.54)
    after    the window carrying the page's tint, the page painting none (this change)
    solid    a window that isn't frosted: the window's own solid colour, as before and after

Only the window is stood in for; the page is Skykeep's own build with the stub the browser
suites use (stub.mjs), a frosted Kestrel theme, and Photos open. Nothing of the person's: no
data, no keyring, no session bus of theirs, and not Skykeep itself (a second Skykeep would find
their sign-in by its app id).

    python3 .uiverify/frost-resize.py window <url> before|after|solid
        the window, class skykeep-frost-proof, 900 × 600

    python3 .uiverify/frost-resize.py count <frames dir> [x0 y0 x1 y1]
        each recorded frame: the pixels where the desktop shows through the window. A frame
        with more than a few is a frame that showed the desktop through the window.

The window is put on a display of its own (a headless output), over a window standing in for
the desktop (`backdrop`), resized between two sizes by the compositor and recorded frame by frame; the
backdrop is a fine checkerboard, crisp where seen directly and an even violet where the
compositor blurs it behind a see-through window: violet is the desktop seen through the window.
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
KESTREL = {"schema": 1, "name": "Kestrel", "window": {"material": "frosted", "tint": 0.42},
           "dark": {"background": "#000000", "sheet": "#141414", "field": "#272727", "separator": "#2e2e2e",
                    "text": "#f5f5f5", "accent": "#69b2ff"}}


def window(url, mode):
    import gi

    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import Gdk, GLib, Gtk, WebKit2

    GLib.set_prgname("skykeep-frost-proof")
    Gtk.init(None)
    stub = subprocess.run(
        ["node", "--input-type=module", "-e",
         "import { installStub, SERVICES } from './stub.mjs';"
         "const opts = { screen: 'library', services: SERVICES, twoFactor: null };"
         "process.stdout.write(`(${installStub.toString()})(${JSON.stringify(opts)});`);"],
        cwd=HERE, capture_output=True, text=True, check=True).stdout
    frosted = mode != "solid"
    # The theme chosen and the window see-through (frost.rs's answer), before the page runs; and
    # window_tint answered as main.rs does, the colour handed to the window here.
    page = """
    window.__themes = [{ file: "kestrel", text: %(theme)s }];
    window.__frost = { now: %(frosted)s, possible: true, chosen: %(frosted)s };
    localStorage.setItem("skykeep.theme", "kestrel");
    window.__photos = Array.from({ length: 400 }, (_, i) => ({ id: `q${i}`, master: `mq${i}`, takenAt: 1792600000 - i * 90000,
      addedAt: 1792600000 - i * 90000, kind: "image", width: 4032, height: 3024, duration: null, filename: `IMG_${i}.JPG`,
      size: 2400000, uti: "public.jpeg", favorite: false, hidden: false, deleted: false, deletedAt: null, subtype: 0, changeTag: null }));
    const hold = () => {
      const inner = window.__TAURI_INTERNALS__;
      if (!inner?.invoke || inner.__tinted) return;
      const invoke = inner.invoke.bind(inner);
      inner.invoke = (cmd, args, opts) => {
        if (cmd !== "window_tint") return invoke(cmd, args, opts);
        window.webkit.messageHandlers.tint.postMessage(JSON.stringify(args));
        return Promise.resolve(%(answer)s);
      };
      inner.__tinted = true;
    };
    hold();
    document.addEventListener("readystatechange", hold);
    """ % {"theme": json.dumps(json.dumps(KESTREL)), "frosted": "true" if frosted else "false",
           "answer": {"before": "null", "after": "args.alpha !== undefined && args.alpha < 255", "solid": "false"}[mode]}

    colour = [0.0, 0.0, 0.0, 0.0 if frosted else 1.0]
    win = Gtk.Window(title="skykeep-frost-proof")
    win.set_default_size(900, 600)
    win.set_visual(win.get_screen().get_rgba_visual())
    win.set_app_paintable(True)

    def draw(w, cr):
        # tao's own: the child's whole box filled with the window's colour, replacing what was there.
        import cairo

        a = w.get_child().get_allocation() if w.get_child() else w.get_allocation()
        cr.rectangle(a.x, a.y, a.width, a.height)
        cr.set_source_rgba(*colour)
        cr.set_operator(cairo.OPERATOR_SOURCE)
        cr.fill()
        cr.set_operator(cairo.OPERATOR_OVER)
        return False

    win.connect("draw", draw)
    manager = WebKit2.UserContentManager()
    manager.add_script(WebKit2.UserScript(stub + page, WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                          WebKit2.UserScriptInjectionTime.START, None, None))

    def tinted(_m, result):
        args = json.loads(result.get_js_value().to_string())
        r, g, b = args["rgb"]
        if not frosted:
            a = 255
        elif mode == "before":
            a = 0  # 0.1.54: a frosted window left clear
        else:
            a = args.get("alpha", 255)
        colour[:] = [r / 255, g / 255, b / 255, a / 255]
        said = f"window_tint {args} -> window rgba({r}, {g}, {b}, {a})"
        print(said, flush=True)
        if os.environ.get("FROST_LOG"):
            with open(os.environ["FROST_LOG"], "a") as f:
                f.write(said + "\n")
        win.queue_draw()

    manager.connect("script-message-received::tint", tinted)
    manager.register_script_message_handler("tint")
    view = WebKit2.WebView.new_with_user_content_manager(manager)
    # wry, for a see-through window: the view itself clear.
    view.set_background_color(Gdk.RGBA(0, 0, 0, 0))
    win.add(view)
    view.load_uri(url.rstrip("/") + "/?app=photos")
    win.connect("destroy", Gtk.main_quit)
    win.show_all()
    Gtk.main()


def backdrop():
    """A desktop to see through the window: a fine checkerboard of magenta and cyan. Seen
    directly it is crisp; seen through a see-through window the compositor blurs it to one even
    violet; behind the window's tint it is dark."""
    import gi

    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gtk

    GLib.set_prgname("skykeep-frost-backdrop")
    Gtk.init(None)
    win = Gtk.Window(title="skykeep-frost-backdrop")
    win.set_default_size(1920, 1080)
    win.set_app_paintable(True)

    def draw(w, cr):
        import cairo

        tile = cairo.ImageSurface(cairo.FORMAT_RGB24, 4, 4)
        t = cairo.Context(tile)
        for x, y, c in ((0, 0, (1, 0, 1)), (2, 0, (0, 1, 1)), (0, 2, (0, 1, 1)), (2, 2, (1, 0, 1))):
            t.set_source_rgb(*c)
            t.rectangle(x, y, 2, 2)
            t.fill()
        pattern = cairo.SurfacePattern(tile)
        pattern.set_extend(cairo.EXTEND_REPEAT)
        pattern.set_filter(cairo.FILTER_NEAREST)
        cr.set_source(pattern)
        cr.paint()
        return True

    win.connect("draw", draw)
    win.connect("destroy", Gtk.main_quit)
    win.show_all()
    Gtk.main()


def count(folder, roi=None):
    """Frames in which the desktop shows through the window: pixels of the checkerboard as the
    compositor blurs it behind a see-through window (an even violet, about 128, 128, 255), which
    neither the crisp board around the window nor anything the window paints is."""
    import numpy as np
    from PIL import Image

    frames = sorted(f for f in os.listdir(folder) if f.endswith(".png"))
    seen = []
    for name in frames:
        px = np.asarray(Image.open(os.path.join(folder, name)).convert("RGB")).astype(int)
        if roi:
            # Only where the window can be: a panel over the display is left out.
            px = px[roi[1]:roi[3], roi[0]:roi[2]]
        through = (abs(px[..., 0] - 128) <= 40) & (abs(px[..., 1] - 128) <= 40) & (px[..., 2] >= 215)
        seen.append((name, int(through.sum())))
    # A few stray pixels (antialiased edges) are not a frame of the desktop.
    showing = [f for f in seen if f[1] > 400]
    print(json.dumps({"frames": len(seen), "framesShowingTheDesktop": len(showing),
                      "worstPixels": max((n for _, n in seen), default=0), "examples": showing[:6]}))
    return len(showing)


if __name__ == "__main__":
    what = sys.argv[1]
    if what == "window":
        window(sys.argv[2], sys.argv[3])
    elif what == "backdrop":
        backdrop()
    elif what == "count":
        sys.exit(1 if count(sys.argv[2], [int(v) for v in sys.argv[3:7]] if len(sys.argv) > 6 else None) else 0)
