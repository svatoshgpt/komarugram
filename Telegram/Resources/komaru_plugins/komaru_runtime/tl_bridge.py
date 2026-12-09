# This is the source code of KomaruGram for Desktop.
#
# exteraGram plugins build requests from org.telegram.tgnet.TLRPC classes
# and peers from the Android MessagesController. Here TLRPC.TL_<name>
# objects only collect the fields a plugin sets, and send_request turns them
# into the Telethon request of the same TL name right before sending:
# TL_messages_sendScreenshotNotification becomes
# functions.messages.SendScreenshotNotificationRequest. Peers stay lazy
# until then, so a plugin can ask for one synchronously.
import inspect
import random

NAMESPACES = {
    "account", "auth", "bots", "channels", "chatlists", "contacts",
    "folders", "fragment", "help", "langpack", "messages", "payments",
    "phone", "photos", "premium", "smsjobs", "stats", "stickers", "stories",
    "updates", "upload", "users",
}


class TLObject:
    """A TLRPC object as an exteraGram plugin sees it."""

    def __init__(self, **fields):
        self.__dict__.update(fields)

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return None

    def __repr__(self):
        return "%s(%s)" % (type(self).__name__, self.__dict__)


class _TLRPCMeta(type):
    def __getattr__(cls, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        made = type(name, (TLObject,), {})
        setattr(cls, name, made)
        return made


class TLRPC(metaclass=_TLRPCMeta):
    TLObject = TLObject


class LazyPeer:
    """A peer by id, resolved to an input entity when the request is sent.
    Android dialog ids are used: users positive, chats and channels
    negative."""

    def __init__(self, peer_id):
        self.peer_id = int(peer_id)

    async def resolve(self, client):
        from telethon.tl import types
        if self.peer_id > 0:
            return await client.get_input_entity(types.PeerUser(self.peer_id))
        bare = -self.peer_id
        if bare > 1000000000000:
            bare -= 1000000000000
        for make in (types.PeerChannel, types.PeerChat):
            try:
                return await client.get_input_entity(make(bare))
            except (ValueError, TypeError):
                continue
        raise ValueError("Unknown peer %d" % self.peer_id)


class LazyUser(TLObject):
    def __init__(self, user_id, **extra):
        fields = {"id": int(user_id), "access_hash": 0}
        fields.update(extra)
        super().__init__(**fields)


_PEER_CACHE = {}


def cache_peer_info(peer_id, **fields):
    try:
        key = int(peer_id)
    except (TypeError, ValueError):
        return
    entry = _PEER_CACHE.setdefault(key, {})
    for k, v in fields.items():
        if v is not None and v != "":
            entry[k] = v


class MessagesController:
    """The few MessagesController calls request-building plugins make."""

    def __init__(self, account=None):
        self._account = account

    @classmethod
    def getInstance(cls, account=None):
        return cls(account)

    def getInputPeer(self, peer_id):
        return LazyPeer(getattr(peer_id, "id", peer_id))

    getInputUser = getInputPeer
    getInputChannel = getInputPeer

    def getUser(self, user_id):
        try:
            uid = int(user_id)
        except (TypeError, ValueError):
            uid = 0
        cached = _PEER_CACHE.get(uid, {})
        return LazyUser(uid, **cached)

    def getChat(self, chat_id):
        try:
            cid = int(chat_id)
        except (TypeError, ValueError):
            cid = 0
        cached = _PEER_CACHE.get(cid) or _PEER_CACHE.get(-cid) or _PEER_CACHE.get(-(1000000000000 + cid)) or {}
        return TLObject(id=cid, **cached)

    def deleteMessages(self, message_ids, *args, **kwargs):
        from komaru_runtime import context
        manager = context.manager()
        if manager is None or not message_ids:
            return
        ids = list(message_ids) if isinstance(message_ids, (list, tuple, set)) else [message_ids]
        dialog_id = kwargs.get("dialog_id") or kwargs.get("peer")

        async def do_delete():
            client = await manager.accounts.telethon(self._account)
            if dialog_id is not None:
                peer = await LazyPeer(dialog_id).resolve(client)
                await client.delete_messages(peer, ids)
            else:
                await client.delete_messages(None, ids)

        manager.spawn(context.current_record(), do_delete())

    def markDialogAsRead(self, dialog_id, *args, **kwargs):
        from komaru_runtime import context
        manager = context.manager()
        if manager is None:
            return

        async def do_read():
            client = await manager.accounts.telethon(self._account)
            peer = await LazyPeer(dialog_id).resolve(client)
            await client.send_read_acknowledge(peer)

        manager.spawn(context.current_record(), do_read())

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return lambda *args, **kwargs: None


_ENTITY_MAP = {
    "bold": ("TL_messageEntityBold", "MessageEntityBold", None),
    "italic": ("TL_messageEntityItalic", "MessageEntityItalic", None),
    "underline": ("TL_messageEntityUnderline", "MessageEntityUnderline", None),
    "strikeout": ("TL_messageEntityStrike", "MessageEntityStrike", None),
    "code": ("TL_messageEntityCode", "MessageEntityCode", None),
    "pre": ("TL_messageEntityPre", "MessageEntityPre", "language"),
    "spoiler": ("TL_messageEntitySpoiler", "MessageEntitySpoiler", None),
    "blockquote": ("TL_messageEntityBlockquote", "MessageEntityBlockquote", "collapsed"),
    "custom_url": ("TL_messageEntityTextUrl", "MessageEntityTextUrl", "url"),
    "url": ("TL_messageEntityUrl", "MessageEntityUrl", None),
    "email": ("TL_messageEntityEmail", "MessageEntityEmail", None),
    "hashtag": ("TL_messageEntityHashtag", "MessageEntityHashtag", None),
    "cashtag": ("TL_messageEntityCashtag", "MessageEntityCashtag", None),
    "mention": ("TL_messageEntityMention", "MessageEntityMention", None),
    "mention_name": ("TL_messageEntityMentionName", "MessageEntityMentionName", "user_id"),
    "custom_emoji": ("TL_messageEntityCustomEmoji", "MessageEntityCustomEmoji", "document_id"),
    "bot_command": ("TL_messageEntityBotCommand", "MessageEntityBotCommand", None),
}

_TL_NAME_TO_KEY = {}
for _k, (_tl, _tt, _extra) in _ENTITY_MAP.items():
    _TL_NAME_TO_KEY[_tl] = (_k, _extra)
    _TL_NAME_TO_KEY[_tt] = (_k, _extra)


def entities_from_json(items):
    result = []
    for entry in (items or ()):
        kind = str(entry.get("type") or "")
        spec = _ENTITY_MAP.get(kind)
        if not spec:
            continue
        tl_name, _, extra_field = spec
        cls = getattr(TLRPC, tl_name)
        kwargs = {
            "offset": int(entry.get("offset") or 0),
            "length": int(entry.get("length") or 0),
        }
        data = entry.get("data")
        if extra_field == "user_id" and data:
            try:
                kwargs["user_id"] = int(data)
            except (TypeError, ValueError):
                pass
        elif extra_field == "document_id" and data:
            try:
                kwargs["document_id"] = int(data)
            except (TypeError, ValueError):
                pass
        elif extra_field == "collapsed":
            kwargs["collapsed"] = bool(data == "1" or data is True)
        elif extra_field and data is not None:
            kwargs[extra_field] = str(data)
        result.append(cls(**kwargs))
    return result


def entities_to_json(entities):
    result = []
    for ent in (entities or ()):
        if isinstance(ent, dict):
            result.append(ent)
            continue
        cls_name = type(ent).__name__
        mapped = _TL_NAME_TO_KEY.get(cls_name)
        if not mapped:
            continue
        kind, extra_field = mapped
        item = {
            "type": kind,
            "offset": int(getattr(ent, "offset", 0) or 0),
            "length": int(getattr(ent, "length", 0) or 0),
        }
        if extra_field:
            val = getattr(ent, extra_field, None)
            if val is not None:
                if extra_field == "collapsed":
                    item["data"] = "1" if val else ""
                else:
                    item["data"] = str(val)
        result.append(item)
    return result


def to_telethon_entities(entities):
    from telethon.tl import types as tl_types
    from telethon.tl.tlobject import TLObject as TelethonObject
    result = []
    for ent in (entities or ()):
        if isinstance(ent, TelethonObject):
            result.append(ent)
            continue
        if isinstance(ent, dict):
            converted = entities_from_json([ent])
            if not converted:
                continue
            ent = converted[0]
        cls_name = type(ent).__name__
        mapped = _TL_NAME_TO_KEY.get(cls_name)
        if not mapped:
            continue
        kind, extra_field = mapped
        _, tt_name, _ = _ENTITY_MAP[kind]
        tt_cls = getattr(tl_types, tt_name, None)
        if tt_cls is None:
            continue
        kwargs = {
            "offset": int(getattr(ent, "offset", 0) or 0),
            "length": int(getattr(ent, "length", 0) or 0),
        }
        if extra_field:
            val = getattr(ent, extra_field, None)
            if extra_field == "language":
                kwargs["language"] = str(val or "")
            elif extra_field == "collapsed":
                kwargs["collapsed"] = bool(val)
            elif val is not None:
                kwargs[extra_field] = val
        try:
            result.append(tt_cls(**kwargs))
        except Exception:
            pass
    return result


def build_message_object(payload):
    from org.telegram.messenger import MessageObject
    msg_id = int(payload.get("message_id") or 0)
    dialog_id = int(payload.get("dialog_id") or 0)
    sender_id = int(payload.get("sender_id") or 0)
    text = str(payload.get("text") or "")
    out = bool(payload.get("out", False))
    date = int(payload.get("date") or 0)
    reply_to_id = int(payload.get("reply_to") or 0)
    ents = entities_from_json(payload.get("entities") or [])
    reply_header = TLRPC.TL_messageReplyHeader(reply_to_msg_id=reply_to_id) if reply_to_id else None
    owner = TLRPC.TL_message(
        id=msg_id,
        message=text,
        out=out,
        date=date,
        peer_id=dialog_id,
        from_id=sender_id,
        reply_to=reply_header,
        entities=ents,
    )
    return MessageObject(
        owner=owner,
        id=msg_id,
        dialogId=dialog_id,
        senderId=sender_id,
        messageText=text,
        text=text,
        caption=text,
        replyToMsgId=reply_to_id,
    )


def _upper(name):
    return name[:1].upper() + name[1:]


def _telethon_class(name):
    from telethon.tl import functions, types
    bare = name[3:] if name.startswith("TL_") else name
    candidates = []
    space, _, rest = bare.partition("_")
    if rest and space in NAMESPACES:
        candidates += [
            (getattr(functions, space, None), _upper(rest) + "Request"),
            (getattr(types, space, None), _upper(rest)),
        ]
    candidates += [(functions, _upper(bare) + "Request"), (types, _upper(bare))]
    for module, attribute in candidates:
        found = getattr(module, attribute, None) if module else None
        if inspect.isclass(found):
            return found
    raise ValueError("No Telethon type for %s" % name)


async def _convert(value, client):
    from telethon.tl.tlobject import TLObject as TelethonObject
    if isinstance(value, LazyPeer):
        return await value.resolve(client)
    if isinstance(value, TelethonObject):
        return value
    if isinstance(value, (list, tuple)):
        return [await _convert(item, client) for item in value]
    if not isinstance(value, TLObject):
        return value
    cls = _telethon_class(type(value).__name__)
    fields = value.__dict__
    kwargs = {}
    for parameter in list(inspect.signature(cls.__init__).parameters)[1:]:
        if parameter in fields:
            kwargs[parameter] = await _convert(fields[parameter], client)
        elif parameter == "reply_to" and fields.get("reply_to_msg_id") is not None:
            # Older layers had a plain reply_to_msg_id field.
            from telethon.tl.types import InputReplyToMessage
            kwargs[parameter] = InputReplyToMessage(
                reply_to_msg_id=int(fields["reply_to_msg_id"]))
        elif parameter == "random_id":
            kwargs[parameter] = random.randint(-(2 ** 63), 2 ** 63 - 1)
        else:
            kwargs[parameter] = None
    # A required reply_to that the plugin cleared the old way.
    reply_to = inspect.signature(cls.__init__).parameters.get("reply_to")
    if (reply_to is not None
            and reply_to.default is inspect.Parameter.empty
            and kwargs.get("reply_to") is None):
        from telethon.tl.types import InputReplyToMessage
        kwargs["reply_to"] = InputReplyToMessage(reply_to_msg_id=0)
    return cls(**kwargs)


async def to_telethon(request, client):
    return await _convert(request, client)


def _send_proxy(enabled, proxy_type="SOCKS5", address="", port=0,
                username="", password="", secret=""):
    from komaru_runtime import protocol
    if enabled and (not isinstance(address, str) or not address):
        return
    protocol.event(
        "proxy",
        enabled=bool(enabled),
        type=str(proxy_type or "SOCKS5").upper(),
        address=str(address or ""),
        port=int(port or 0),
        username=str(username or ""),
        password=str(password or ""),
        secret=str(secret or ""))


class ProxySettings(TLObject):
    """org.telegram.tgnet.ConnectionsManager.ProxySettings."""

    def __init__(self, address="", port=0, username="", password="",
                 secret="", type="SOCKS5", *args, **kwargs):
        super().__init__(
            address=address, port=port, username=username,
            password=password, secret=secret, type=type)


class ConnectionsManager:
    """The proxy part of ConnectionsManager: it switches the KomaruGram
    proxy, which every account uses."""

    ConnectionStateConnecting = 1
    ConnectionStateWaitingForNetwork = 2
    ConnectionStateConnected = 3
    ConnectionStateConnectingToProxy = 4
    ConnectionStateUpdating = 5
    ProxySettings = ProxySettings

    @staticmethod
    def setProxySettings(enabled, *args):
        if not enabled:
            _send_proxy(False)
            return
        if len(args) == 1 and args[0] is not None:
            settings = args[0]
            secret = str(getattr(settings, "secret", "") or "")
            kind = getattr(settings, "type", None) or ("MTPROTO" if secret else "SOCKS5")
            _send_proxy(
                True, kind,
                getattr(settings, "address", ""),
                getattr(settings, "port", 0),
                getattr(settings, "username", ""),
                getattr(settings, "password", ""),
                secret)
            return
        address, port, username, password, secret = (list(args) + [""] * 5)[:5]
        _send_proxy(
            True, "MTPROTO" if secret else "SOCKS5",
            address, port, username, password, secret)

    @staticmethod
    def getInstance(*args):
        return ConnectionsManager()

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return lambda *args, **kwargs: None
