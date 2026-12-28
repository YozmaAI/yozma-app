"""Yozma on a real Linux desktop, as a person uses it: a debug build, a real X server and a keyboard the
kernel makes, so that a key held down is held the way a hand holds it. Started by linux.sh, which has put
the desktop up. Speech is made up (`YOZMA_STT=live:`), and everything around it is real.

    linux.py <the app> <folder for pictures and logs>

With AS_ON_WAYLAND the app is told it is on Wayland. There it hears its key from the kernel and types with
a keyboard of its own, both of which this X server can tell us about just as well.
"""

import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

from evdev import UInput
from evdev import ecodes as key

APP, OUT = sys.argv[1], Path(sys.argv[2])
HERE = Path(__file__).parent
SAID = "bugun havo juda yaxshi ekan"
WRITTEN = "Bugun havo juda yaxşi ekan"
FIELD = OUT / "field.txt"
AS_ON_WAYLAND = bool(os.environ.get("AS_ON_WAYLAND"))

failures: list[str] = []


def run(*args: str, **more) -> str:
    return subprocess.run(args, capture_output=True, text=True, **more).stdout.strip()


def check(name: str, good: bool, saw: object) -> None:
    print(f"{'ok  ' if good else 'FAIL'} {name}" + ("" if good else f": {saw!r}"), flush=True)
    if not good:
        failures.append(name)


def picture(name: str) -> None:
    subprocess.run(["import", "-window", "root", str(OUT / f"{name}.png")], check=False)


def field() -> str:
    return FIELD.read_text(encoding="utf-8") if FIELD.exists() else ""


def wait_for(good, seconds: float = 6.0) -> bool:
    until = time.time() + seconds
    while time.time() < until:
        if good():
            return True
        time.sleep(0.05)
    return False


keyboard = UInput({key.EV_KEY: list(range(1, 128)) + list(range(183, 195))}, name="Sinov klaviaturasi")
mouse = UInput(
    {key.EV_KEY: [key.BTN_LEFT, key.BTN_RIGHT, key.BTN_MIDDLE], key.EV_REL: [key.REL_X, key.REL_Y, key.REL_WHEEL]}, name="Sinov sichqonchasi"
)


def press(device: UInput, code: int, down: int) -> None:
    device.write(key.EV_KEY, code, down)
    device.syn()
    time.sleep(0.02)


def tap(*codes: int) -> None:
    for code in codes:
        press(keyboard, code, 1)
    for code in reversed(codes):
        press(keyboard, code, 0)


def click_at(x: int, y: int) -> None:
    run("xdotool", "mousemove", str(x), str(y))
    time.sleep(0.4)
    press(mouse, key.BTN_LEFT, 1)
    press(mouse, key.BTN_LEFT, 0)


class Window:
    """Something to dictate into, in front and with the focus."""

    def __init__(self, title: str, *command: str):
        FIELD.write_text("", encoding="utf-8")
        self.process = subprocess.Popen(command)
        assert wait_for(lambda: run("xdotool", "search", "--name", title)), f"{title} did not come up"
        self.id = run("xdotool", "search", "--name", title).splitlines()[-1]
        self.front()

    def front(self) -> None:
        run("xdotool", "windowactivate", "--sync", self.id)
        time.sleep(0.5)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.terminate()
        self.process.wait()
        time.sleep(0.3)


def a_field(kind: str) -> Window:
    return Window(f"field-{kind}", "python3", str(HERE / "linux-field.py"), kind, str(FIELD))


def hold(seconds: float) -> None:
    press(keyboard, key.KEY_RIGHTCTRL, 1)
    time.sleep(seconds)


def let_go() -> None:
    press(keyboard, key.KEY_RIGHTCTRL, 0)


def dictate_by_holding() -> None:
    with a_field("text"):
        # The first dictation opens the microphone cold, which takes this slow machine a second.
        hold(2.9)
        midway = field()
        picture("holding")
        time.sleep(1.6)
        let_go()
        wait_for(lambda: field() == WRITTEN + " ")
        check("words are written while the key is held", midway != "" and WRITTEN.startswith(midway), midway)
        check("the whole sentence stands in the end", field() == WRITTEN + " ", field())
        picture("inserted")
        # The bar still offers Undo.
        time.sleep(0.3)


def dictate_hands_free() -> None:
    with a_field("text"):
        tap(key.KEY_H, key.KEY_I)
        before = field()
        tap(key.KEY_RIGHTCTRL)
        time.sleep(0.1)
        tap(key.KEY_RIGHTCTRL)
        time.sleep(1.9)
        midway = field()
        picture("hands-free")
        time.sleep(1.2)
        tap(key.KEY_RIGHTCTRL)
        wait_for(lambda: field().endswith("ekan "))
        check("hands-free writes while speaking", len(midway) > len(before), midway)
        check("hands-free ends with the sentence after what was there", field() == f"{before}{WRITTEN} ", field())


def cancel() -> None:
    with a_field("text"):
        tap(key.KEY_A)
        hold(2.2)
        midway = field()
        tap(key.KEY_ESC)
        let_go()
        wait_for(lambda: field() == "a", 3)
        check("Esc takes back what was written", len(midway) > 1 and field() == "a", (midway, field()))
        picture("cancelled")


def own_keys_are_safe() -> None:
    with a_field("text"):
        tap(key.KEY_RIGHTCTRL)
        time.sleep(0.1)
        tap(key.KEY_RIGHTCTRL)
        time.sleep(1.9)
        midway = field()
        tap(key.KEY_X)
        time.sleep(1.2)
        tap(key.KEY_RIGHTCTRL)
        time.sleep(1.5)
        check("a key of the person's own stops the writing and stays", len(midway) > 1 and field() == midway + "x", (midway, field()))
        picture("own-key")


def into_a_terminal() -> None:
    with Window("terminal-sinov", "xterm", "-T", "terminal-sinov", "-e", "bash", "--norc", "-c", f"cat > {FIELD}"):
        time.sleep(0.5)
        hold(3.2)
        picture("terminal")
        let_go()
        time.sleep(1.5)
        tap(key.KEY_ENTER)
        time.sleep(0.3)
        # A command line: nothing is made a capital there.
        check("a terminal gets the sentence", field() == WRITTEN.lower() + " \n", field())


def not_into_a_password() -> None:
    with a_field("password"):
        hold(2.6)
        midway = field()
        let_go()
        time.sleep(1.5)
        picture("password")
        check("nothing goes into a password field", midway == "" and field() == "", (midway, field()))


def clipboard_is_kept() -> None:
    subprocess.run(["xclip", "-selection", "clipboard"], input="eski nusxa", text=True, check=True)
    with a_field("text"):
        hold(2.4)
        let_go()
        wait_for(lambda: field().endswith(" ") and len(field()) > 5)
        time.sleep(1.8)
        kept = run("xclip", "-selection", "clipboard", "-o", timeout=5)
        check("what was copied before is still there", kept == "eski nusxa", kept)


def dictate_on_wayland() -> None:
    with a_field("text"):
        hold(2.6)
        midway = field()
        picture("wayland-holding")
        time.sleep(1.0)
        let_go()
        wait_for(lambda: field() == WRITTEN + " ")
        # Nobody tells of clicks or of the app in front there, so nothing may be taken back.
        check("on Wayland the words wait on the bar", midway == "", midway)
        check("on Wayland the sentence is typed by Yozma's own keyboard", field() == WRITTEN + " ", field())


def the_bar_takes_clicks() -> None:
    with a_field("text"):
        # Undo of the dictation before has to be over: until then its buttons stand there.
        time.sleep(7)
        width, height = (int(part) for part in run("xdotool", "getdisplaygeometry").split())
        run("xdotool", "mousemove", str(width // 2), str(height - 14))
        time.sleep(0.8)
        picture("bar-hover")
        click_at(width // 2, height - 14)
        time.sleep(2.0)
        picture("bar-listening")
        # The check mark, on the right of the wider pill.
        click_at(width // 2 + 29, height - 17)
        wait_for(lambda: field().endswith(" "))
        check("the bar starts and ends a dictation by itself", field().strip() != "" and WRITTEN.startswith(field().strip()), field())


def hub() -> tuple[str, int, int]:
    """The Hub's window and its size, or no window."""
    found = run("xdotool", "search", "--name", "^Yozma$").splitlines()
    if not found:
        return "", 0, 0
    told = dict(line.split("=") for line in run("xdotool", "getwindowgeometry", "--shell", found[-1]).splitlines() if "=" in line)
    return found[-1], int(told.get("WIDTH", 0)), int(told.get("HEIGHT", 0))


def the_hub_opens_large_and_keeps_a_chosen_size() -> None:
    window, width, height = hub()
    check("the Hub takes most of the screen", abs(width - 1126) < 12 and abs(height - 736) < 12, (width, height))
    run("xdotool", "windowsize", "--sync", window, "900", "600")
    time.sleep(0.5)
    # As a person closes a window: openbox asks it to close, and Yozma sees that.
    run("xdotool", "windowactivate", "--sync", window)
    tap(key.KEY_LEFTALT, key.KEY_F4)
    check("it closes", wait_for(lambda: hub()[0] == ""), hub())
    global app
    app.terminate()
    app.wait(10)
    # Whoever has dictated is not shown the window at a start, unless it is asked for.
    app = subprocess.Popen([APP, "--hub"], env=ENV, stdout=log, stderr=subprocess.STDOUT)
    check("it comes back as it was left", wait_for(lambda: hub()[1:] == (900, 600), 30), hub())
    picture("hub-again")


if AS_ON_WAYLAND:
    # What the rule Yozma asks for does, for a person who sits at the screen.
    subprocess.run("sudo chmod a+rw /dev/input/event*", shell=True, check=True)
    PARTS = (dictate_on_wayland, not_into_a_password, clipboard_is_kept)
else:
    PARTS = (
        dictate_by_holding,
        dictate_hands_free,
        cancel,
        own_keys_are_safe,
        into_a_terminal,
        not_into_a_password,
        clipboard_is_kept,
        the_bar_takes_clicks,
        the_hub_opens_large_and_keeps_a_chosen_size,
    )

log = open(OUT / "app.log", "w", encoding="utf-8")
ENV = {
    **os.environ,
    "YOZMA_DATA_DIR": str(OUT / "data"),
    "YOZMA_STT": f"live:{SAID}",
    **({"XDG_SESSION_TYPE": "wayland"} if AS_ON_WAYLAND else {}),
}
app = subprocess.Popen([APP], env=ENV, stdout=log, stderr=subprocess.STDOUT)
try:
    check("the bar is on the screen", wait_for(lambda: run("xdotool", "search", "--name", "Yozma Bar"), 30), "no window")
    check("the Hub comes up for the first steps", wait_for(lambda: run("xdotool", "search", "--name", "^Yozma$"), 30), "no window")
    time.sleep(6)
    picture("hub")
    for part in PARTS:
        try:
            part()
        except Exception as error:  # noqa: BLE001 - one broken part must not hide the others
            check(part.__name__, False, error)
        time.sleep(1)
        if app.poll() is not None:
            check("the app keeps running", False, app.returncode)
            break
finally:
    app.terminate()
    try:
        app.wait(5)
    except subprocess.TimeoutExpired:
        app.kill()
    log.close()
    own = OUT / "data" / "logs" / "yozma.log"
    if own.exists():
        shutil.copy(own, OUT / "yozma.log")
        print(own.read_text(encoding="utf-8", errors="replace"))

print(f"{len(failures)} failed" if failures else "all good")
sys.exit(bool(failures))
