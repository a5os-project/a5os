"""Prints the text on the clipboard and primary selection of $DISPLAY, or nothing when both
are empty. No tool that reads them is always installed."""
import ctypes
import time


def main():
    x, pointer, long = ctypes.CDLL('libX11.so.6'), ctypes.c_void_p, ctypes.c_ulong
    x.XOpenDisplay.restype = pointer
    for name in ('XInternAtom', 'XDefaultRootWindow', 'XCreateSimpleWindow', 'XGetSelectionOwner'):
        getattr(x, name).restype = long
    display = pointer(x.XOpenDisplay(None))
    assert display.value, 'No display'

    def atom(name):
        return long(x.XInternAtom(display, name, 0))
    found = []
    for selection in (b'CLIPBOARD', b'PRIMARY'):
        if not x.XGetSelectionOwner(display, atom(selection)):
            continue
        window = long(x.XCreateSimpleWindow(display, long(x.XDefaultRootWindow(display)), 0, 0, 1, 1, 0,
                                            long(0), long(0)))
        x.XConvertSelection(display, atom(selection), atom(b'UTF8_STRING'), atom(b'OUT'), window, long(0))
        x.XFlush(display)
        time.sleep(0.3)
        kind, bits, count, left, data = long(), ctypes.c_int(), long(), long(), ctypes.c_char_p()
        x.XGetWindowProperty(display, window, atom(b'OUT'), ctypes.c_long(0), ctypes.c_long(999), 0, long(0),
                             *map(ctypes.byref, (kind, bits, count, left, data)))
        found.append(f'{selection.decode()}={data.value!r}')
    print(' '.join(found))


main()
