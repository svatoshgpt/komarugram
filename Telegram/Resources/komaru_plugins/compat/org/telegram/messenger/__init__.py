# This is the source code of KomaruGram for Desktop.
#
# org.telegram.messenger compatibility shims for mobile exteraGram/AyuGram
# plugins. Common controllers and static helpers map to the desktop bridge,
# while anything Android-specific falls back to Stub.
import os
import random

from android_utils import AndroidUtilities, LocaleController
from komaru_runtime import context, stubs
from komaru_runtime.tl_bridge import ConnectionsManager, MessagesController


class UserConfig:
    MAX_ACCOUNT_COUNT = 4
    selectedAccount = 0

    @staticmethod
    def getInstance(account=None):
        from client_utils import get_user_config
        return get_user_config(account)


class SendMessageParams:
    def __init__(self, **kwargs):
        self.__dict__.update(kwargs)

    @classmethod
    def of(cls, *args, **kwargs):
        if len(args) >= 2 and isinstance(args[0], str):
            # SendMessageParams.of(message, peer, replyToMsg, replyToTopMsg, webPage, searchLinks, entities, ...)
            keys = (
                "message", "peer", "replyToMsg", "replyToTopMsg",
                "webPage", "searchLinks", "entities", "replyMarkup",
                "scheduleDate", "notify",
            )
            data = dict(zip(keys, args))
            data.update(kwargs)
            return cls(**data)
        data = dict(kwargs)
        if args and "peer" not in data:
            data["peer"] = args[0]
        if len(args) > 1 and "message" not in data:
            data["message"] = args[1]
        return cls(**data)


class SendMessagesHelper:
    SendMessageParams = SendMessageParams

    def __init__(self, account=None):
        self._account = account

    @classmethod
    def getInstance(cls, account=None):
        return cls(account)

    def sendMessage(self, params, *args, **kwargs):
        from client_utils import send_message
        if isinstance(params, dict):
            payload = dict(params)
        else:
            payload = dict(getattr(params, "__dict__", {}) or {})
        return send_message(payload, account=self._account)


class ChatObject:
    @staticmethod
    def isChannel(chat):
        if chat is None:
            return False
        if getattr(chat, "broadcast", False) or getattr(chat, "megagroup", False):
            return True
        name = type(chat).__name__
        return "Channel" in name or "channel" in name

    @staticmethod
    def isMegagroup(chat):
        return bool(getattr(chat, "megagroup", False))

    @staticmethod
    def isNotInChat(chat):
        return bool(getattr(chat, "left", False) or getattr(chat, "kicked", False))

    @staticmethod
    def canSendMessages(chat, *args, **kwargs):
        return not ChatObject.isNotInChat(chat)

    @staticmethod
    def hasAdminRights(chat):
        return bool(getattr(chat, "creator", False) or getattr(chat, "admin_rights", None))


class UserObject:
    @staticmethod
    def getUserName(user):
        if user is None:
            return ""
        first = str(getattr(user, "first_name", "") or "")
        last = str(getattr(user, "last_name", "") or "")
        full = (first + " " + last).strip()
        if full:
            return full
        username = str(getattr(user, "username", "") or "")
        return ("@" + username) if username else str(getattr(user, "id", ""))

    @staticmethod
    def getFirstName(user, *args, **kwargs):
        if user is None:
            return ""
        return str(getattr(user, "first_name", "") or UserObject.getUserName(user))

    @staticmethod
    def isDeleted(user):
        return bool(getattr(user, "deleted", False))

    @staticmethod
    def isReplyUser(user):
        return getattr(user, "id", None) == 708513


class ContactsController:
    def __init__(self, account=None):
        self._account = account

    @classmethod
    def getInstance(cls, account=None):
        return cls(account)

    @staticmethod
    def formatName(first_name, last_name="", *args, **kwargs):
        return (str(first_name or "") + " " + str(last_name or "")).strip()


class NotificationCenter:
    @classmethod
    def getInstance(cls, account=None):
        return stubs.Stub()

    @classmethod
    def getGlobalInstance(cls):
        return stubs.Stub()


class ApplicationLoader:
    applicationContext = stubs.Stub()

    @staticmethod
    def getFilesDirFixed():
        manager = context.manager()
        return manager.data_dir if manager else os.getcwd()


class SharedConfig:
    @staticmethod
    def deviceIsHigh():
        return True

    @staticmethod
    def deviceIsAverage():
        return False

    @staticmethod
    def deviceIsLow():
        return False


class Utilities:
    random = random.Random()


class MessageObject(stubs.Stub):
    def __init__(self, owner=None, **fields):
        self.messageOwner = owner
        for key, value in fields.items():
            setattr(self, key, value)

    def getId(self):
        return int(getattr(self, "id", getattr(self.messageOwner, "id", 0)) or 0)

    def getDialogId(self):
        return int(getattr(self, "dialogId", 0) or 0)

    def getSenderId(self):
        return int(getattr(self, "senderId", 0) or 0)

    def isOut(self):
        return bool(getattr(self.messageOwner, "out", False))

    def isOutOwner(self):
        return self.isOut()


def __getattr__(name):
    if name.startswith("__") and name.endswith("__"):
        raise AttributeError(name)
    made = stubs._StubMeta(name, (stubs.Stub,), {})
    globals()[name] = made
    return made
