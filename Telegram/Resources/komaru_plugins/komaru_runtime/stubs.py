# This is the source code of KomaruGram for Desktop.
#
# Android and Java modules that exteraGram plugins import. They do not
# exist on desktop, so these stand-ins accept any attribute, call or
# subclass and do nothing, which lets a plugin import cleanly and reach its
# own "not available" branches instead of failing to load at all.
import importlib.abc
import importlib.machinery
import sys
import types

PREFIXES = (
    "java", "javax", "android", "androidx", "dalvik", "kotlin",
    "org.telegram", "com.exteragram", "com.google.android", "de.robv",
    "frida_gadget_api", "dynamic_proxy",
    "com.chaquo", "chaquopy", "com.radolyn", "okhttp3", "org.json",
    "android_hidden_api", "io.github", "net.bytebuddy",
)


class _StubMeta(type):
    def __getattr__(cls, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        stub = _StubMeta(name, (Stub,), {})
        setattr(cls, name, stub)
        return stub

    def __bool__(cls):
        return False

    def __iter__(cls):
        return iter(())

    def __or__(cls, other):
        return other if isinstance(other, int) else 0

    def __ror__(cls, other):
        return other if isinstance(other, int) else 0

    def __and__(cls, other):
        return 0

    def __rand__(cls, other):
        return 0

    def __getitem__(cls, key):
        return Stub()


class Stub(metaclass=_StubMeta):
    def __init__(self, *args, **kwargs):
        pass

    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        return Stub()

    def __call__(self, *args, **kwargs):
        return Stub()

    def __bool__(self):
        return False

    def __iter__(self):
        return iter(())

    def __len__(self):
        return 0

    def __int__(self):
        return 0

    def __index__(self):
        return 0

    def __float__(self):
        return 0.0

    def __str__(self):
        return ""

    def __repr__(self):
        return "<AndroidStub>"

    def __format__(self, spec):
        return ""

    def __getitem__(self, key):
        return Stub()

    def __setitem__(self, key, value):
        pass

    def __delitem__(self, key):
        pass

    def __contains__(self, item):
        return False

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        return False

    def __or__(self, other):
        return other if isinstance(other, int) else 0

    def __ror__(self, other):
        return other if isinstance(other, int) else 0

    def __and__(self, other):
        return 0

    def __rand__(self, other):
        return 0

    def __xor__(self, other):
        return other if isinstance(other, int) else 0

    def __rxor__(self, other):
        return other if isinstance(other, int) else 0

    def __invert__(self):
        return ~0

    def __add__(self, other):
        return other if isinstance(other, (int, float, str)) else Stub()

    def __radd__(self, other):
        return other if isinstance(other, (int, float, str)) else Stub()

    def __sub__(self, other):
        return -other if isinstance(other, (int, float)) else Stub()

    def __rsub__(self, other):
        return other if isinstance(other, (int, float)) else Stub()

    def __mul__(self, other):
        return 0 if isinstance(other, (int, float)) else Stub()

    def __rmul__(self, other):
        return 0 if isinstance(other, (int, float)) else Stub()

    def __truediv__(self, other):
        return 0.0

    def __lt__(self, other):
        return False

    def __le__(self, other):
        return isinstance(other, Stub)

    def __gt__(self, other):
        return False

    def __ge__(self, other):
        return isinstance(other, Stub)

    def __eq__(self, other):
        return isinstance(other, Stub)

    def __hash__(self):
        return 0


class _StubModule(types.ModuleType):
    def __getattr__(self, name):
        if name.startswith("__") and name.endswith("__"):
            raise AttributeError(name)
        stub = _StubMeta(name, (Stub,), {})
        setattr(self, name, stub)
        return stub


class _Finder(importlib.abc.MetaPathFinder, importlib.abc.Loader):
    def find_spec(self, fullname, path=None, target=None):
        if any(fullname == p
               or fullname.startswith(p + ".")
               or p.startswith(fullname + ".") for p in PREFIXES):
            return importlib.machinery.ModuleSpec(fullname, self, is_package=True)
        return None

    def create_module(self, spec):
        module = _StubModule(spec.name)
        module.__path__ = []
        return module

    def exec_module(self, module):
        pass


def install():
    sys.meta_path.append(_Finder())
