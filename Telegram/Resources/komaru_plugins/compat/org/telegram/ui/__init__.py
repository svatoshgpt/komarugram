# This is the source code of KomaruGram for Desktop.
#
# org.telegram.ui compatibility shims for mobile exteraGram/AyuGram plugins.
from komaru_runtime import protocol, stubs


class Theme:
    key_windowBackgroundWhite = "windowBackgroundWhite"
    key_windowBackgroundWhiteBlackText = "windowBackgroundWhiteBlackText"
    key_windowBackgroundWhiteGrayText = "windowBackgroundWhiteGrayText"
    key_windowBackgroundWhiteBlueText = "windowBackgroundWhiteBlueText"
    key_windowBackgroundWhiteRedText = "windowBackgroundWhiteRedText"
    key_chats_actionBackground = "chats_actionBackground"
    key_dialogBackground = "dialogBackground"
    key_dialogTextBlack = "dialogTextBlack"

    @staticmethod
    def getColor(key, resources_provider=None):
        text = str(key or "")
        if "Blue" in text or "action" in text:
            return 0xFF3390EC
        if "Red" in text:
            return 0xFFE53935
        if "Gray" in text:
            return 0xFF8E8E93
        if "Black" in text or "Text" in text:
            return 0xFFFFFFFF
        return 0xFF1C1C1E

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return stubs.Stub()


class _BulletinHandle:
    def __init__(self, text):
        self._text = str(text or "")

    def show(self, *args, **kwargs):
        if self._text:
            protocol.event("toast", text=self._text)
        return self

    def setDuration(self, *args, **kwargs):
        return self


class BulletinFactory:
    @classmethod
    def of(cls, *args, **kwargs):
        return cls()

    @classmethod
    def global_(cls):
        return cls()

    @staticmethod
    def createSimpleBulletin(icon, title, subtitle="", *args, **kwargs):
        text = str(title or "")
        if subtitle:
            text = (text + "\n" if text else "") + str(subtitle)
        return _BulletinHandle(text)

    @staticmethod
    def createCopyBulletin(text="Copied", *args, **kwargs):
        return _BulletinHandle(text)

    @staticmethod
    def createErrorBulletin(text="Error", *args, **kwargs):
        return _BulletinHandle(text)

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return lambda *args, **kwargs: _BulletinHandle("")


import sys
import types


class _ActionBarModule(types.ModuleType):
    Theme = Theme

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return stubs._StubMeta(name, (stubs.Stub,), {})


class _ComponentsModule(types.ModuleType):
    BulletinFactory = BulletinFactory

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return stubs._StubMeta(name, (stubs.Stub,), {})


ActionBar = _ActionBarModule(__name__ + ".ActionBar")
Components = _ComponentsModule(__name__ + ".Components")
sys.modules[__name__ + ".ActionBar"] = ActionBar
sys.modules[__name__ + ".Components"] = Components


def __getattr__(name):
    if name.startswith("__") and name.endswith("__"):
        raise AttributeError(name)
    made = stubs._StubMeta(name, (stubs.Stub,), {})
    globals()[name] = made
    return made
