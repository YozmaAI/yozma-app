"""A window with a text field, or a password field, that writes down what is in it: linux.py looks there."""

import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

kind, path = sys.argv[1], sys.argv[2]
window = Gtk.Window(title=f"field-{kind}")
window.set_default_size(700, 300)
window.connect("destroy", Gtk.main_quit)


def note(text: str) -> None:
    with open(path, "w", encoding="utf-8") as out:
        out.write(text)


if kind == "password":
    field = Gtk.Entry(visibility=False, input_purpose=Gtk.InputPurpose.PASSWORD)
    field.connect("changed", lambda entry: note(entry.get_text()))
else:
    field = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD)
    field.get_buffer().connect("changed", lambda buffer: note(buffer.get_property("text")))
note("")
window.add(field)
window.show_all()
field.grab_focus()
Gtk.main()
