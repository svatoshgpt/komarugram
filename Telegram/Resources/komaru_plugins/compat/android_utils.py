# This is the source code of KomaruGram for Desktop.
#
# exteraGram Android helpers (SDK 1.4.6.5) that make sense on desktop.
import logging
from typing import Any

from extera_utils.lifecycle import ManagedCallback, bind, bind_task
from komaru_runtime import context, protocol
from log_utils import dump


def log(data: Any, *args, **kwargs):
    record = context.current_record()
    name = "plugin." + record.id if record else "plugin"
    if isinstance(data, (str, int, float, bool)) or data is None:
        text = str(data)
    else:
        text = dump(data)
    logging.getLogger(name).info("%s", text)


def run_on_ui_thread(fn, delay: int = 0):
    # The host loop is the closest thing to a UI thread: callbacks run one
    # after another, like on Android's main looper.
    manager = context.manager()
    record = context.current_record()

    def call():
        with context.running(record):
            try:
                fn()
            except Exception:
                if record:
                    record.log_exception("run_on_ui_thread")

    callback = bind_task(call, once=True)
    if callback.cancelled:
        return callback

    if manager is None:
        callback()
        return callback

    if delay:
        handle = manager.loop.call_later(max(delay, 0) / 1000.0, callback)
        callback.set_cancel(handle.cancel)
    else:
        handle = manager.loop.call_soon_threadsafe(callback)
        callback.set_cancel(handle.cancel)
    return callback


def copy_to_clipboard(text, *args, **kwargs):
    protocol.event("clipboard", text=str(text))
    return True


def show_toast(text, *args, **kwargs):
    protocol.event("toast", text=str(text))


class R:
    def __init__(self, fn=None):
        if fn is not None and not callable(fn):
            raise TypeError("fn must be callable")
        if fn is None:
            self._fn = None
        else:
            self._fn = fn if isinstance(fn, ManagedCallback) else bind_task(fn)

    def run(self):
        if self._fn is not None:
            self._fn()

    __call__ = run


class OnClickListener:
    def __init__(self, fn=None):
        self.fn = bind(fn) if callable(fn) else fn

    def onClick(self, view=None):
        if callable(self.fn):
            self.fn(view)


class OnLongClickListener(OnClickListener):
    def onLongClick(self, view=None):
        if callable(self.fn):
            result = self.fn(view)
            return True if result is None else bool(result)
        return False


def dp(value) -> int:
    try:
        return int(round(float(value)))
    except Exception:
        return 0


def format_file_size(size, remove_zero=False, *args, **kwargs) -> str:
    try:
        value = float(size)
    except Exception:
        return "0 B"
    units = ("B", "KB", "MB", "GB", "TB")
    idx = 0
    while abs(value) >= 1024.0 and idx < len(units) - 1:
        value /= 1024.0
        idx += 1
    if idx == 0:
        return f"{int(value)} {units[idx]}"
    text = f"{value:.1f}"
    if remove_zero and text.endswith(".0"):
        text = text[:-2]
    return f"{text} {units[idx]}"


def open_url(url, *args, **kwargs) -> bool:
    target = str(url or "").strip()
    if not target:
        return False
    protocol.event("open_url", url=target)
    return True


def get_last_fragment(*args, **kwargs):
    from komaru_runtime.stubs import Stub
    return Stub()


def get_current_activity(*args, **kwargs):
    from komaru_runtime.stubs import Stub
    return Stub()


class _DisplaySize:
    x = 1920
    y = 1080


class _AndroidUtilities:
    density = 1.0
    displaySize = _DisplaySize()
    statusBarHeight = 0
    dp = staticmethod(dp)
    copyToClipboard = staticmethod(copy_to_clipboard)
    runOnUIThread = staticmethod(run_on_ui_thread)
    showToast = staticmethod(show_toast)
    formatFileSize = staticmethod(format_file_size)

    @staticmethod
    def isTablet():
        return True

    def __getattr__(self, name):
        from komaru_runtime.stubs import Stub
        return Stub()


class _LocaleController:
    @staticmethod
    def getString(key, *args, **kwargs):
        return str(key)

    @staticmethod
    def formatString(key, *args, **kwargs):
        if args:
            try:
                return str(key) % args
            except Exception:
                return " ".join([str(key)] + [str(a) for a in args])
        return str(key)

    @staticmethod
    def formatPluralString(key, count, *args, **kwargs):
        return f"{count} {key}"

    @staticmethod
    def getInstance():
        return LocaleController

    @staticmethod
    def getCurrentLocale():
        import locale
        return locale.getlocale()[0] or "en"

    def __getattr__(self, name):
        from komaru_runtime.stubs import Stub
        return Stub()


AndroidUtilities = _AndroidUtilities()
LocaleController = _LocaleController()
