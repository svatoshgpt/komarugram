# This is the source code of KomaruGram for Desktop.
#
# exteraGram dialogs (SDK 1.4.6.5) bridged to native KomaruGram boxes when
# interactive buttons or items are attached, or toasts for simple alerts.
import uuid

from extera_utils.lifecycle import bind
from komaru_runtime import context, protocol


class AlertDialogBuilder:
    ALERT_TYPE_MESSAGE = 0
    ALERT_TYPE_LOADING = 2
    ALERT_TYPE_SPINNER = 3
    BUTTON_POSITIVE = -1
    BUTTON_NEGATIVE = -2
    BUTTON_NEUTRAL = -3

    def __init__(self, context_arg=None, progress_style=ALERT_TYPE_MESSAGE, resources_provider=None, *args, **kwargs):
        self._context = context_arg
        self._progress_style = progress_style
        self._title = ""
        self._message = ""
        self._red_buttons = []
        self._buttons = {}
        self._items = []
        self._items_listener = None
        self._cancelable = True
        self._alert_id = None

    def get_context(self):
        return self._context

    def set_title(self, title):
        self._title = str(title or "")
        return self

    def set_message(self, message):
        self._message = str(message or "")
        return self

    def set_positive_button(self, text, listener=None):
        self._buttons[self.BUTTON_POSITIVE] = (
            str(text or "OK"),
            bind(listener) if callable(listener) else None,
        )
        return self

    def set_negative_button(self, text, listener=None):
        self._buttons[self.BUTTON_NEGATIVE] = (
            str(text or "Cancel"),
            bind(listener) if callable(listener) else None,
        )
        return self

    def set_neutral_button(self, text, listener=None):
        self._buttons[self.BUTTON_NEUTRAL] = (
            str(text or ""),
            bind(listener) if callable(listener) else None,
        )
        return self

    def set_items(self, items, listener=None):
        self._items = [str(item) for item in (items or ())]
        self._items_listener = bind(listener) if callable(listener) else None
        return self

    def make_button_red(self, button_type):
        if button_type not in self._red_buttons:
            self._red_buttons.append(button_type)
        return self

    def create(self):
        return self

    def show(self):
        manager = context.manager()
        has_interactive = bool(self._buttons or self._items)
        if manager is not None and has_interactive:
            self._alert_id = uuid.uuid4().hex
            manager.register_alert(self._alert_id, self, context.current_record())
            payload = {
                "id": self._alert_id,
                "title": self._title,
                "message": self._message,
                "cancelable": self._cancelable,
                "red": list(self._red_buttons),
            }
            if self.BUTTON_POSITIVE in self._buttons:
                payload["positive"] = self._buttons[self.BUTTON_POSITIVE][0]
            if self.BUTTON_NEGATIVE in self._buttons:
                payload["negative"] = self._buttons[self.BUTTON_NEGATIVE][0]
            if self.BUTTON_NEUTRAL in self._buttons:
                payload["neutral"] = self._buttons[self.BUTTON_NEUTRAL][0]
            if self._items:
                payload["items"] = self._items
            protocol.event("alert", **payload)
            return self

        text = self._title
        if self._message:
            text = (text + "\n" if text else "") + self._message
        if text:
            protocol.event("toast", text=text)
        return self

    def _handle_result(self, which: int):
        if which >= 0 and self._items_listener is not None:
            self._items_listener(self, which)
        elif which in self._buttons:
            cb = self._buttons[which][1]
            if callable(cb):
                cb(self, which)

    def dismiss(self):
        if self._alert_id:
            protocol.event("alert_dismiss", id=self._alert_id)
            manager = context.manager()
            if manager is not None:
                manager.pop_alert(self._alert_id)
            self._alert_id = None

    def get_dialog(self):
        return self

    def get_button(self, button_type):
        return None

    def set_progress(self, progress):
        pass

    def set_cancelable(self, cancelable):
        self._cancelable = bool(cancelable)
        return self

    def set_canceled_on_touch_outside(self, cancel):
        return self

    def __getattr__(self, name):
        def chain(*args, **kwargs):
            return self
        return chain
