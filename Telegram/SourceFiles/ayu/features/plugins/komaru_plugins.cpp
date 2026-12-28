// This is the source code of KomaruGram for Desktop.
#include "ayu/features/plugins/komaru_plugins.h"

#include "ayu/features/plugins/plugin_permissions.h"
#include "config.h"
#include "core/application.h"
#include "core/core_settings.h"
#include "data/data_peer.h"
#include "data/data_session.h"
#include "lang/lang_keys.h"
#include "main/main_account.h"
#include "main/main_domain.h"
#include "main/main_session.h"
#include "mtproto/mtp_instance.h"
#include "base/call_delayed.h"
#include "core/click_handler_types.h"
#include "data/data_channel.h"
#include "data/data_chat.h"
#include "data/data_user.h"
#include "history/history.h"
#include "history/history_item.h"
#include "styles/style_layers.h"
#include "styles/style_settings.h"
#include "ui/layers/generic_box.h"
#include "ui/toast/toast.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/labels.h"
#include "window/window_controller.h"

#include <QtCore/QDir>
#include <QtCore/QDirIterator>
#include <QtCore/QFile>
#include <QtCore/QFileInfo>
#include <QtCore/QJsonDocument>
#include <QtCore/QLocale>
#include <QtCore/QProcess>
#include <QtCore/QStandardPaths>
#include <QtCore/QSysInfo>
#include <QtCore/QTimer>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>

#include <deque>

namespace KomaruPlugins {
namespace {

constexpr auto kPackages = {
	"telethon==1.45.0",
	"kurigram==2.2.26",
	"pyyaml==6.0.3",
	// For the built-in tg-ws-proxy.
	"cryptography",
	"certifi",
	"httpx[http2]==0.28.1",
};
// They only speed encryption up, for Kurigram and Telethon, and may have no
// wheels for a new Python.
constexpr auto kOptionalPackages = { "tgcrypto==1.2.5", "cryptg" };
constexpr auto kRuntimeVersion = 3;
constexpr auto kProbeTimeout = 10000;
constexpr auto kStartDelay = 5000;
constexpr auto kStopTimeout = 3000;
constexpr auto kSendHookTimeout = 1500;
constexpr auto kRestartDelay = 1000;
constexpr auto kRestartWindow = crl::time(60 * 1000);
constexpr auto kRestartsInWindow = 3;
constexpr auto kCreateNoWindow = 0x08000000;

struct State {
	rpl::variable<RuntimeState> runtime = RuntimeState::Missing;
	rpl::variable<QString> status;
	QProcess *process = nullptr;
	QByteArray buffer;
	int nextId = 0;
	base::flat_map<int, Done> waiting;
	std::vector<QByteArray> queued;
	std::vector<PluginInfo> plugins;
	rpl::event_stream<> pluginsChanged;
	rpl::event_stream<QString> settingsChanged;
	rpl::lifetime lifetime;
	bool ready = false;
	bool started = false;
	std::vector<crl::time> crashes;
};

[[nodiscard]] State &Instance() {
	static auto result = State();
	return result;
}

[[nodiscard]] QString Root() {
	return cWorkingDir() + u"tdata/plugins/"_q;
}

// Plugins use the Python installed on the computer; Telethon and Kurigram
// are installed for it with pip into tdata, not into that Python.
[[nodiscard]] QString RuntimeDir() {
	return Root() + u"runtime/"_q;
}

[[nodiscard]] QString DataDir() {
	return Root() + u"data/"_q;
}

[[nodiscard]] QString HostDir() {
	return Root() + u"host/"_q;
}

[[nodiscard]] QString SitePackages() {
	return RuntimeDir() + u"site-packages"_q;
}

[[nodiscard]] QString DisabledPath() {
	return Root() + u"disabled"_q;
}

[[nodiscard]] QString MarkerPath() {
	return RuntimeDir() + u"komaru-runtime.json"_q;
}

[[nodiscard]] QJsonObject ReadMarker() {
	auto file = QFile(MarkerPath());
	if (!file.open(QIODevice::ReadOnly)) {
		return {};
	}
	return QJsonDocument::fromJson(file.readAll()).object();
}

// The interpreter the packages were installed for.
[[nodiscard]] QString PythonExecutable() {
	return ReadMarker().value(u"python"_q).toString();
}

[[nodiscard]] bool RuntimeInstalled() {
	const auto marker = ReadMarker();
	const auto python = marker.value(u"python"_q).toString();
	return (marker.value(u"version"_q).toInt() == kRuntimeVersion)
		&& !python.isEmpty()
		&& QFile::exists(python);
}

[[nodiscard]] bool AnyPluginEnabled() {
	auto file = QFile(DataDir() + u"state.json"_q);
	if (!file.open(QIODevice::ReadOnly)) {
		return false;
	}
	const auto enabled = QJsonDocument::fromJson(file.readAll())
		.object().value(u"enabled"_q).toObject();
	for (auto i = enabled.begin(); i != enabled.end(); ++i) {
		if (i.value().toBool()) {
			return true;
		}
	}
	return false;
}

void Fail(const QString &text) {
	auto &state = Instance();
	LOG(("Komaru Plugins Error: %1").arg(text));
	state.status = text;
	state.runtime = RuntimeState::Failed;
}

[[nodiscard]] bool WriteFile(const QString &path, const QByteArray &bytes) {
	QDir().mkpath(QFileInfo(path).absolutePath());
	auto file = QFile(path);
	return file.open(QIODevice::WriteOnly | QIODevice::Truncate)
		&& (file.write(bytes) == bytes.size());
}

void HideConsole(not_null<QProcess*> process) {
#ifdef Q_OS_WIN
	process->setCreateProcessArgumentsModifier([](
			QProcess::CreateProcessArguments *args) {
		args->flags |= kCreateNoWindow;
	});
#endif // Q_OS_WIN
}

// Runs a candidate and returns the real interpreter path when it is
// Python 3.9 or newer with pip.
[[nodiscard]] QString ProbePython(
		const QString &program,
		const QStringList &prefix) {
	if (program.isEmpty()) {
		return QString();
	}
	auto process = QProcess();
	HideConsole(&process);
	process.start(program, prefix + QStringList{
		u"-c"_q,
		u"import sys, pip; print(sys.executable if sys.version_info >= "
			"(3, 9) else '')"_q,
	});
	if (!process.waitForFinished(kProbeTimeout)
		|| process.exitStatus() != QProcess::NormalExit
		|| process.exitCode() != 0) {
		process.kill();
		return QString();
	}
	const auto result = QString::fromLocal8Bit(
		process.readAllStandardOutput()).trimmed();
	return QFile::exists(result) ? result : QString();
}

[[nodiscard]] QString FindPython() {
#ifdef Q_OS_WIN
	// The python.exe in WindowsApps only opens the Store.
	const auto real = [](const QString &name) {
		const auto path = QStandardPaths::findExecutable(name);
		return path.contains(u"WindowsApps"_q, Qt::CaseInsensitive)
			? QString()
			: path;
	};
	for (const auto &name : { u"python"_q, u"python3"_q }) {
		if (const auto found = ProbePython(real(name), {}); !found.isEmpty()) {
			return found;
		}
	}
	if (const auto found = ProbePython(real(u"py"_q), { u"-3"_q })
		; !found.isEmpty()) {
		return found;
	}
	// The python.org installer leaves PATH alone unless asked to.
	const auto roots = {
		qEnvironmentVariable("LOCALAPPDATA") + u"/Programs/Python"_q,
		qEnvironmentVariable("ProgramFiles"),
		qEnvironmentVariable("ProgramFiles(x86)"),
	};
	for (const auto &root : roots) {
		auto folders = QDir(root).entryList(
			{ u"Python3*"_q },
			QDir::Dirs | QDir::NoDotAndDotDot,
			QDir::Name | QDir::Reversed);
		for (const auto &folder : folders) {
			const auto path = root + '/' + folder + u"/python.exe"_q;
			if (const auto found = ProbePython(path, {}); !found.isEmpty()) {
				return found;
			}
		}
	}
	return QString();
#else // Q_OS_WIN
	for (const auto &name : { u"python3"_q, u"python"_q }) {
		const auto path = QStandardPaths::findExecutable(name);
		if (const auto found = ProbePython(path, {}); !found.isEmpty()) {
			return found;
		}
	}
	return QString();
#endif // Q_OS_WIN
}

void RunPip(
		const QString &python,
		const QStringList &packages,
		Fn<void(bool ok, QString output)> done) {
	auto arguments = QStringList{
		u"-m"_q,
		u"pip"_q,
		u"install"_q,
		u"--disable-pip-version-check"_q,
		u"--no-warn-script-location"_q,
		u"--upgrade"_q,
		u"--target"_q,
		SitePackages(),
	} + packages;
	const auto process = new QProcess(QCoreApplication::instance());
	HideConsole(process);
	process->setProcessChannelMode(QProcess::MergedChannels);
	QObject::connect(process, &QProcess::finished, [=](
			int code,
			QProcess::ExitStatus status) {
		const auto output = QString::fromUtf8(process->readAll());
		process->deleteLater();
		done(status == QProcess::NormalExit && code == 0, output);
	});
	QObject::connect(process, &QProcess::errorOccurred, [=](
			QProcess::ProcessError error) {
		if (error == QProcess::FailedToStart) {
			process->deleteLater();
			done(false, u"Python could not be started"_q);
		}
	});
	process->start(python, arguments);
}

[[nodiscard]] bool PackagePresent(const QString &package) {
	const auto name = package.section('=', 0, 0);
	return !QDir(SitePackages()).entryList(
		{ name + u"*"_q },
		QDir::Dirs | QDir::Files | QDir::NoDotAndDotDot).isEmpty();
}

// Goes over what is missing, so a failed package gets another try on the
// next launch. Only wheels: building from source needs a compiler and takes
// long to fail.
void InstallOptional(const QString &python, int index, Fn<void()> done) {
	if (index >= int(kOptionalPackages.size())) {
		done();
		return;
	}
	const auto package = QString::fromLatin1(
		*(kOptionalPackages.begin() + index));
	if (PackagePresent(package)) {
		InstallOptional(python, index + 1, done);
		return;
	}
	RunPip(python, { u"--only-binary=:all:"_q, package }, [=](bool, QString) {
		InstallOptional(python, index + 1, done);
	});
}

void InstallPackages(const QString &python) {
	auto &state = Instance();
	state.status = u"Installing Telethon and Kurigram…"_q;
	QDir(SitePackages()).removeRecursively();
	QDir().mkpath(SitePackages());
	auto packages = QStringList();
	for (const auto package : kPackages) {
		packages.push_back(QString::fromLatin1(package));
	}
	RunPip(python, packages, [=](bool ok, QString output) {
		if (!ok) {
			const auto lines = output.trimmed().split('\n');
			Fail(lines.isEmpty() ? u"pip failed"_q : lines.back().trimmed());
			return;
		}
		const auto finish = [=] {
			auto marker = QJsonObject();
			marker.insert(u"version"_q, kRuntimeVersion);
			marker.insert(u"python"_q, python);
			WriteFile(MarkerPath(), QJsonDocument(marker).toJson());
			Instance().status = QString();
			Instance().runtime = RuntimeState::Ready;
			EnsureHost();
		};
		InstallOptional(python, 0, finish);
	});
}


void CopyHostScripts() {
	const auto prefix = u":/komaru_plugins"_q;
	auto i = QDirIterator(prefix, QDir::Files, QDirIterator::Subdirectories);
	while (i.hasNext()) {
		const auto source = i.next();
		const auto target = HostDir() + source.mid(prefix.size() + 1);
		auto in = QFile(source);
		if (!in.open(QIODevice::ReadOnly)) {
			continue;
		}
		const auto content = in.readAll();
		auto existing = QFile(target);
		if (existing.open(QIODevice::ReadOnly)
			&& existing.readAll() == content) {
			continue;
		}
		existing.close();
		WriteFile(target, content);
	}
}

[[nodiscard]] QString AppArchitecture() {
	return QSysInfo::buildCpuArchitecture()
		.replace(u"x86_64"_q, u"x64"_q)
		.replace(u"i386"_q, u"x86"_q);
}

[[nodiscard]] int AccountIndex(not_null<Main::Account*> account) {
	for (const auto &[index, existing] : Core::App().domain().accounts()) {
		if (existing.get() == account) {
			return index;
		}
	}
	return -1;
}

// What plugins know of an account. Its key stays here: the host sends
// every request through this client (see RunPluginRequest), since Telegram
// revokes a key it sees used from two places at once.
[[nodiscard]] std::optional<QJsonObject> AccountEntry(
		int index,
		not_null<Main::Account*> account) {
	if (!account->sessionExists()) {
		return std::nullopt;
	}
	auto &mtp = account->mtp();
	auto result = QJsonObject();
	result.insert(u"index"_q, index);
	result.insert(
		u"user_id"_q,
		QString::number(account->session().userId().bare));
	result.insert(u"dc_id"_q, mtp.mainDcId());
	result.insert(u"test"_q, mtp.isTestMode());
	if (const auto self = account->session().user()) {
		result.insert(u"first_name"_q, self->firstName);
		result.insert(u"last_name"_q, self->lastName);
		result.insert(u"username"_q, self->username());
		result.insert(u"phone"_q, self->phone());
		result.insert(u"premium"_q, self->isPremium());
	}
	return result;
}

void SendAccounts() {
	auto accounts = QJsonArray();
	auto device = QJsonObject();
	for (const auto &[index, account] : Core::App().domain().accounts()) {
		if (const auto entry = AccountEntry(index, account.get())) {
			accounts.push_back(*entry);
			if (device.isEmpty()) {
				auto &mtp = account->mtp();
				device.insert(u"model"_q, mtp.deviceModel());
				device.insert(u"system"_q, mtp.systemVersion());
				device.insert(u"app"_q, AppArchitecture());
			}
		}
	}
	device.insert(u"lang"_q, Lang::Id().left(2));
	device.insert(
		u"system_lang"_q,
		QLocale::system().name().section('_', 0, 0));
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"accounts"_q);
	command.insert(u"api_id"_q, ApiId);
	command.insert(u"api_hash"_q, QString::fromLatin1(ApiHash));
	command.insert(u"device"_q, device);
	command.insert(u"accounts"_q, accounts);
	Request(command);
}

[[nodiscard]] std::vector<PluginMenuItem> ParseMenu(const QJsonValue &value) {
	auto result = std::vector<PluginMenuItem>();
	for (const auto &entry : value.toArray()) {
		const auto object = entry.toObject();
		result.push_back({
			.id = object.value(u"id"_q).toString(),
			.type = object.value(u"type"_q).toString(),
			.text = object.value(u"text"_q).toString(),
			.subtext = object.value(u"subtext"_q).toString(),
		});
	}
	return result;
}

// A plugin switches the proxy every account uses, as ConnectionsManager
// does on Android.
void ApplyPluginProxy(const QJsonObject &message) {
	if (!message.value(u"enabled"_q).toBool()) {
		Core::App().setCurrentProxy(
			Core::App().settings().proxy().selected(),
			MTP::ProxyData::Settings::Disabled);
		return;
	}
	const auto type = message.value(u"type"_q).toString();
	auto proxy = MTP::ProxyData();
	proxy.host = message.value(u"address"_q).toString();
	proxy.port = uint32(message.value(u"port"_q).toInt());
	if (type == u"MTPROTO"_q) {
		proxy.type = MTP::ProxyData::Type::Mtproto;
		proxy.password = message.value(u"secret"_q).toString();
	} else {
		proxy.type = (type == u"HTTP"_q)
			? MTP::ProxyData::Type::Http
			: MTP::ProxyData::Type::Socks5;
		proxy.user = message.value(u"username"_q).toString();
		proxy.password = message.value(u"password"_q).toString();
	}
	if (proxy.host.isEmpty() || !proxy.port || !proxy) {
		LOG(("Komaru Plugins: proxy from a plugin ignored, %1:%2"
			).arg(proxy.host).arg(proxy.port));
		return;
	}
	auto &list = Core::App().settings().proxy().list();
	if (!ranges::contains(list, proxy)) {
		list.push_back(proxy);
	}
	Core::App().setCurrentProxy(proxy, MTP::ProxyData::Settings::Enabled);
	Core::App().saveSettingsDelayed();
}

[[nodiscard]] bool Allowed(const PluginInfo &plugin, PluginAction action) {
	return Permission(plugin.id, action).value_or(false);
}

// Updates and the send hook reach only plugins allowed to read and change messages.
void SyncHookPermissions() {
	auto &state = Instance();
	auto updates = QJsonArray();
	auto hooks = QJsonArray();
	for (const auto &plugin : state.plugins) {
		if (!plugin.loaded) {
			continue;
		}
		const auto check = [&](bool wanted, PluginAction action, QJsonArray &list) {
			if (!wanted) {
				return;
			} else if (const auto known = Permission(plugin.id, action)) {
				if (*known) {
					list.push_back(plugin.id);
				}
			} else {
				CheckPermission(plugin.id, plugin.name, action, [](bool) {});
			}
		};
		check(plugin.wantsUpdates, PluginAction::MessagesRead, updates);
		check(plugin.sendHook, PluginAction::MessagesOutgoing, hooks);
	}
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"permissions"_q);
	command.insert(u"updates"_q, updates);
	command.insert(u"send_hook"_q, hooks);
	Request(std::move(command));
}

void ParsePlugins(const QJsonValue &value) {
	auto &state = Instance();
	state.plugins.clear();
	for (const auto &entry : value.toArray()) {
		const auto object = entry.toObject();
		state.plugins.push_back({
			.id = object.value(u"id"_q).toString(),
			.name = object.value(u"name"_q).toString(),
			.description = object.value(u"description"_q).toString(),
			.author = object.value(u"author"_q).toString(),
			.version = object.value(u"version"_q).toString(),
			.format = object.value(u"format"_q).toString(),
			.runtime = object.value(u"runtime"_q).toString(),
			.error = object.value(u"error"_q).toString(),
			.enabled = object.value(u"enabled"_q).toBool(),
			.loaded = object.value(u"loaded"_q).toBool(),
			.hasSettings = object.value(u"has_settings"_q).toBool(),
			.sendHook = object.value(u"send_hook"_q).toBool(),
			.wantsUpdates = object.value(u"wants_updates"_q).toBool(),
			.menu = ParseMenu(object.value(u"menu"_q)),
			.permissions = object.value(u"permissions"_q).toVariant()
				.toStringList(),
		});
	}
	state.pluginsChanged.fire({});
	SyncHookPermissions();
}

[[nodiscard]] Main::Account *AccountByIndex(int index) {
	for (const auto &[existing, account] : Core::App().domain().accounts()) {
		if (existing == index) {
			return account.get();
		}
	}
	return nullptr;
}

void ReplyToPluginRequest(QJsonObject reply) {
	reply.insert(u"cmd"_q, u"invoke_result"_q);
	Request(std::move(reply));
}

[[nodiscard]] QString PluginName(const QString &id) {
	for (const auto &plugin : Instance().plugins) {
		if (plugin.id == id) {
			return plugin.name;
		}
	}
	return id;
}

// The method under the invokeWith* wrappers, by its constructor id.
[[nodiscard]] MethodInfo RequestMethod(const QByteArray &data) {
	const auto ints = reinterpret_cast<const mtpPrime*>(data.constData());
	const auto count = int(data.size() / sizeof(mtpPrime));
	auto offset = 0;
	while (offset < count) {
		const auto id = uint32(ints[offset]);
		if (id == mtpc_invokeWithLayer) {
			offset += 2;
		} else if (id == mtpc_invokeWithoutUpdates) {
			offset += 1;
		} else if (id == mtpc_invokeAfterMsg) {
			offset += 3;
		} else {
			return LookupMethod(id);
		}
	}
	return { nullptr, PluginAction::Forbidden };
}

void SendPluginRequest(
	not_null<Main::Account*> account,
	const QByteArray &data,
	const QJsonObject &reply);

// A request a plugin made, serialized by Telethon. It goes out on this
// client's own connection like any request of ours, and the raw result or
// error goes back.
void RunPluginRequest(const QJsonObject &message) {
	const auto requestId = message.value(u"request"_q).toInt();
	const auto accountIndex = message.value(u"account"_q).toInt();
	auto reply = QJsonObject();
	reply.insert(u"request"_q, requestId);
	reply.insert(u"account"_q, accountIndex);
	const auto fail = [=](int code, const QString &type) {
		auto result = reply;
		result.insert(u"ok"_q, false);
		result.insert(u"code"_q, code);
		result.insert(u"type"_q, type);
		ReplyToPluginRequest(std::move(result));
	};
	const auto account = AccountByIndex(accountIndex);
	const auto data = QByteArray::fromBase64(
		message.value(u"data"_q).toString().toLatin1());
	if (!account || !account->sessionExists()) {
		fail(401, u"ACCOUNT_NOT_AVAILABLE"_q);
		return;
	} else if (data.isEmpty() || (data.size() % sizeof(mtpPrime))) {
		fail(400, u"BAD_REQUEST_DATA"_q);
		return;
	}
	const auto plugin = message.value(u"plugin"_q).toString();
	const auto method = RequestMethod(data);
	const auto name = method.name
		? QString::fromLatin1(method.name)
		: u"unknown"_q;
	CheckPermission(plugin, PluginName(plugin), method.action, [=](
			bool allowed) {
		if (method.action != PluginAction::Base) {
			LogPermission(plugin, name, allowed);
		}
		// The user may answer late, after the account is gone.
		const auto account = AccountByIndex(accountIndex);
		if (!allowed) {
			fail(403, u"PLUGIN_PERMISSION_DENIED"_q);
		} else if (!account || !account->sessionExists()) {
			fail(401, u"ACCOUNT_NOT_AVAILABLE"_q);
		} else {
			SendPluginRequest(account, data, reply);
		}
	});
}

void SendPluginRequest(
		not_null<Main::Account*> account,
		const QByteArray &data,
		const QJsonObject &reply) {
	const auto ints = uint32(data.size() / sizeof(mtpPrime));
	auto request = MTP::details::SerializedRequest::Prepare(ints);
	const auto offset = request->size();
	request->resize(offset + ints);
	memcpy(request->data() + offset, data.constData(), data.size());
	account->mtp().sendSerialized(
		MTP::details::GetNextRequestId(),
		std::move(request),
		MTP::ResponseHandler{
			.done = [=](const MTP::Response &response) {
				auto result = reply;
				result.insert(u"ok"_q, true);
				result.insert(u"data"_q, QString::fromLatin1(QByteArray(
					reinterpret_cast<const char*>(response.reply.constData()),
					response.reply.size() * sizeof(mtpPrime)).toBase64()));
				ReplyToPluginRequest(std::move(result));
				return true;
			},
			.fail = [=](const MTP::Error &error, const MTP::Response &) {
				auto result = reply;
				result.insert(u"ok"_q, false);
				result.insert(u"code"_q, error.code());
				result.insert(u"type"_q, error.type());
				ReplyToPluginRequest(std::move(result));
				return true;
			},
		},
		0,
		0,
		0);
}

// Telethon in the host has no access hashes; the client gives it the peer.
void RunPluginInputPeer(const QJsonObject &message) {
	auto reply = QJsonObject();
	reply.insert(u"request"_q, message.value(u"request"_q).toInt());
	reply.insert(u"account"_q, message.value(u"account"_q).toInt());
	const auto account = AccountByIndex(message.value(u"account"_q).toInt());
	const auto bare = message.value(u"id"_q).toVariant().toULongLong();
	const auto kind = message.value(u"kind"_q).toString();
	const auto id = (kind == u"channel"_q)
		? peerFromChannel(ChannelId(bare))
		: (kind == u"chat"_q)
		? peerFromChat(ChatId(bare))
		: peerFromUser(UserId(bare));
	const auto peer = (account && account->sessionExists())
		? account->session().data().peerLoaded(id)
		: nullptr;
	if (!peer) {
		reply.insert(u"ok"_q, false);
		reply.insert(u"code"_q, 400);
		reply.insert(u"type"_q, u"PEER_ID_INVALID"_q);
	} else {
		auto buffer = mtpBuffer();
		peer->input().write(buffer);
		reply.insert(u"ok"_q, true);
		reply.insert(u"data"_q, QString::fromLatin1(QByteArray(
			reinterpret_cast<const char*>(buffer.constData()),
			buffer.size() * sizeof(mtpPrime)).toBase64()));
	}
	ReplyToPluginRequest(std::move(reply));
}

[[nodiscard]] QJsonArray EntitiesToJson(const EntitiesInText &entities) {
	auto result = QJsonArray();
	for (const auto &entity : entities) {
		auto type = QString();
		switch (entity.type()) {
		case EntityType::Bold: type = u"bold"_q; break;
		case EntityType::Italic: type = u"italic"_q; break;
		case EntityType::Underline: type = u"underline"_q; break;
		case EntityType::StrikeOut: type = u"strikeout"_q; break;
		case EntityType::Code: type = u"code"_q; break;
		case EntityType::Pre: type = u"pre"_q; break;
		case EntityType::Spoiler: type = u"spoiler"_q; break;
		case EntityType::Blockquote: type = u"blockquote"_q; break;
		case EntityType::CustomUrl: type = u"custom_url"_q; break;
		case EntityType::Url: type = u"url"_q; break;
		case EntityType::Email: type = u"email"_q; break;
		case EntityType::Hashtag: type = u"hashtag"_q; break;
		case EntityType::Cashtag: type = u"cashtag"_q; break;
		case EntityType::Mention: type = u"mention"_q; break;
		case EntityType::MentionName: type = u"mention_name"_q; break;
		case EntityType::CustomEmoji: type = u"custom_emoji"_q; break;
		case EntityType::BotCommand: type = u"bot_command"_q; break;
		default: break;
		}
		if (type.isEmpty()) {
			continue;
		}
		auto obj = QJsonObject();
		obj.insert(u"type"_q, type);
		obj.insert(u"offset"_q, entity.offset());
		obj.insert(u"length"_q, entity.length());
		if (!entity.data().isEmpty()) {
			obj.insert(u"data"_q, entity.data());
		}
		result.push_back(obj);
	}
	return result;
}

[[nodiscard]] EntitiesInText EntitiesFromJson(const QJsonArray &items) {
	auto result = EntitiesInText();
	for (const auto &entry : items) {
		const auto obj = entry.toObject();
		const auto kind = obj.value(u"type"_q).toString();
		auto type = EntityType::Invalid;
		if (kind == u"bold"_q) type = EntityType::Bold;
		else if (kind == u"italic"_q) type = EntityType::Italic;
		else if (kind == u"underline"_q) type = EntityType::Underline;
		else if (kind == u"strikeout"_q) type = EntityType::StrikeOut;
		else if (kind == u"code"_q) type = EntityType::Code;
		else if (kind == u"pre"_q) type = EntityType::Pre;
		else if (kind == u"spoiler"_q) type = EntityType::Spoiler;
		else if (kind == u"blockquote"_q) type = EntityType::Blockquote;
		else if (kind == u"custom_url"_q) type = EntityType::CustomUrl;
		else if (kind == u"url"_q) type = EntityType::Url;
		else if (kind == u"email"_q) type = EntityType::Email;
		else if (kind == u"hashtag"_q) type = EntityType::Hashtag;
		else if (kind == u"cashtag"_q) type = EntityType::Cashtag;
		else if (kind == u"mention"_q) type = EntityType::Mention;
		else if (kind == u"mention_name"_q) type = EntityType::MentionName;
		else if (kind == u"custom_emoji"_q) type = EntityType::CustomEmoji;
		else if (kind == u"bot_command"_q) type = EntityType::BotCommand;
		if (type == EntityType::Invalid) {
			continue;
		}
		result.push_back(EntityInText(
			type,
			obj.value(u"offset"_q).toInt(),
			obj.value(u"length"_q).toInt(),
			obj.value(u"data"_q).toString()));
	}
	return result;
}

base::flat_map<QString, QPointer<Ui::GenericBox>> &ActiveAlerts() {
	static auto result = base::flat_map<QString, QPointer<Ui::GenericBox>>();
	return result;
}

void SendAlertResult(const QString &alertId, std::optional<int> which, bool dismiss) {
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"alert_result"_q);
	command.insert(u"alert_id"_q, alertId);
	if (which.has_value()) {
		command.insert(u"which"_q, *which);
	}
	if (dismiss) {
		command.insert(u"dismiss"_q, true);
	}
	Request(std::move(command));
}

void ShowPluginAlert(const QJsonObject &message) {
	const auto window = Core::App().activePrimaryWindow();
	if (!window) {
		return;
	}
	const auto alertId = message.value(u"id"_q).toString();
	const auto title = message.value(u"title"_q).toString();
	const auto body = message.value(u"message"_q).toString();
	const auto items = message.value(u"items"_q).toArray();
	const auto positive = message.value(u"positive"_q).toString();
	const auto negative = message.value(u"negative"_q).toString();
	const auto neutral = message.value(u"neutral"_q).toString();
	const auto red = message.value(u"red"_q).toArray();
	const auto isRed = [&](int buttonId) {
		for (const auto &v : red) {
			if (v.toInt() == buttonId) {
				return true;
			}
		}
		return false;
	};

	const auto answered = std::make_shared<bool>(false);
	auto box = Box([=](not_null<Ui::GenericBox*> box) {
		if (!title.isEmpty()) {
			box->setTitle(rpl::single(title));
		}
		if (!body.isEmpty()) {
			const auto label = box->addRow(
				object_ptr<Ui::FlatLabel>(
					box,
					rpl::single(body),
					st::boxLabel),
				st::boxPadding);
			label->setSelectable(true);
		}
		for (auto i = 0; i < items.size(); ++i) {
			const auto text = items[i].toString();
			const auto btn = box->addRow(
				object_ptr<Ui::SettingsButton>(
					box,
					rpl::single(text),
					st::settingsButtonNoIcon),
				style::margins());
			btn->setClickedCallback([=] {
				if (!*answered) {
					*answered = true;
					SendAlertResult(alertId, i, true);
				}
				box->closeBox();
			});
		}
		const auto addBtn = [&](const QString &text, int which, bool left) {
			if (text.isEmpty()) {
				return;
			}
			const auto &style = isRed(which)
				? st::attentionBoxButton
				: st::defaultBoxButton;
			const auto cb = [=] {
				if (!*answered) {
					*answered = true;
					SendAlertResult(alertId, which, true);
				}
				box->closeBox();
			};
			if (left) {
				box->addLeftButton(rpl::single(text), cb, style);
			} else {
				box->addButton(rpl::single(text), cb, style);
			}
		};
		addBtn(positive, -1, false);
		addBtn(negative, -2, false);
		addBtn(neutral, -3, true);
		box->boxClosing() | rpl::on_next([=] {
			ActiveAlerts().remove(alertId);
			if (!*answered) {
				*answered = true;
				SendAlertResult(alertId, std::nullopt, true);
			}
		}, box->lifetime());
	});
	ActiveAlerts()[alertId] = box.data();
	window->show(std::move(box));
}

void HandleEvent(const QJsonObject &message) {
	auto &state = Instance();
	const auto event = message.value(u"event"_q).toString();
	if (event == u"ready"_q) {
		state.ready = true;
		for (const auto &line : base::take(state.queued)) {
			state.process->write(line);
		}
		SendAccounts();
		Refresh();
	} else if (event == u"changed"_q) {
		Refresh();
	} else if (event == u"settings_changed"_q) {
		state.settingsChanged.fire(message.value(u"plugin"_q).toString());
	} else if (event == u"invoke"_q) {
		RunPluginRequest(message);
	} else if (event == u"input_peer"_q) {
		RunPluginInputPeer(message);
	} else if (event == u"proxy"_q) {
		ApplyPluginProxy(message);
	} else if (event == u"toast"_q) {
		Ui::Toast::Show(message.value(u"text"_q).toString());
	} else if (event == u"clipboard"_q) {
		QGuiApplication::clipboard()->setText(
			message.value(u"text"_q).toString());
	} else if (event == u"open_url"_q) {
		UrlClickHandler::Open(message.value(u"url"_q).toString());
	} else if (event == u"alert"_q) {
		ShowPluginAlert(message);
	} else if (event == u"alert_dismiss"_q) {
		const auto id = message.value(u"id"_q).toString();
		if (const auto box = ActiveAlerts().take(id)) {
			if (*box) {
				(*box)->closeBox();
			}
		}
	} else if (event == u"log"_q) {
		LOG(("Komaru Plugin %1: %2").arg(
			message.value(u"plugin"_q).toString(),
			message.value(u"text"_q).toString()));
	}
}

void HandleLine(const QByteArray &line) {
	const auto message = QJsonDocument::fromJson(line).object();
	if (message.isEmpty()) {
		return;
	}
	if (message.contains(u"event"_q)) {
		HandleEvent(message);
		return;
	}
	auto &state = Instance();
	const auto id = message.value(u"id"_q).toInt();
	const auto i = state.waiting.find(id);
	if (i == end(state.waiting)) {
		return;
	}
	const auto done = std::move(i->second);
	state.waiting.erase(i);
	if (done) {
		done(
			message.value(u"result"_q),
			message.value(u"ok"_q).toBool()
				? QString()
				: message.value(u"error"_q).toString(u"error"_q));
	}
}

void ReadOutput() {
	auto &state = Instance();
	if (!state.process) {
		return;
	}
	state.buffer += state.process->readAllStandardOutput();
	while (true) {
		const auto newline = state.buffer.indexOf('\n');
		if (newline < 0) {
			break;
		}
		const auto line = state.buffer.left(newline);
		state.buffer.remove(0, newline + 1);
		HandleLine(line);
	}
}

void HostStopped() {
	auto &state = Instance();
	if (state.process) {
		state.process->deleteLater();
		state.process = nullptr;
	}
	state.ready = false;
	state.buffer.clear();
	state.queued.clear();
	for (auto &[id, done] : base::take(state.waiting)) {
		if (done) {
			done(QJsonValue(), u"The plugin host stopped"_q);
		}
	}
	for (auto &plugin : state.plugins) {
		plugin.loaded = false;
	}
	state.pluginsChanged.fire({});
}

void StartHost(bool afterCrash = false);

// The host blames and turns off the plugin that killed it, then comes back;
// a host that keeps dying stays down until the plugins screen opens.
void RestartAfterCrash() {
	auto &state = Instance();
	const auto now = crl::now();
	state.crashes.erase(
		ranges::remove_if(state.crashes, [&](crl::time when) {
			return now - when > kRestartWindow;
		}),
		end(state.crashes));
	if (int(state.crashes.size()) >= kRestartsInWindow) {
		LOG(("Komaru Plugins: the host keeps crashing, left stopped."));
		return;
	}
	state.crashes.push_back(now);
	base::call_delayed(kRestartDelay, [] {
		if (!Core::Quitting() && PluginsEnabled()) {
			StartHost(true);
			Refresh();
		}
	});
}

void StartHost(bool afterCrash) {
	auto &state = Instance();
	if (state.process || !PluginsEnabled() || !RuntimeInstalled()) {
		return;
	}
	QDir().mkpath(DataDir());
	CopyHostScripts();
	const auto process = new QProcess(QCoreApplication::instance());
	state.process = process;
	HideConsole(process);
	auto environment = QProcessEnvironment::systemEnvironment();
	environment.insert(u"PYTHONIOENCODING"_q, u"utf-8"_q);
	environment.insert(u"PYTHONUNBUFFERED"_q, u"1"_q);
	environment.insert(u"PYTHONPATH"_q, SitePackages());
	process->setProcessEnvironment(environment);
	process->setStandardErrorFile(DataDir() + u"host-stderr.log"_q);
	QObject::connect(process, &QProcess::readyReadStandardOutput, ReadOutput);
	QObject::connect(process, &QProcess::finished, [=](
			int code,
			QProcess::ExitStatus status) {
		if (Instance().process != process) {
			return;
		}
		HostStopped();
		if ((code != 0 || status == QProcess::CrashExit)
			&& !Core::Quitting()
			&& PluginsEnabled()) {
			LOG(("Komaru Plugins: the host died with %1.").arg(code));
			RestartAfterCrash();
		}
	});
	QObject::connect(process, &QProcess::errorOccurred, [=](
			QProcess::ProcessError error) {
		if (error == QProcess::FailedToStart
			&& Instance().process == process) {
			HostStopped();
		}
	});
	auto arguments = QStringList{
		HostDir() + u"host.py"_q,
		u"--data"_q,
		DataDir(),
	};
	if (afterCrash) {
		arguments.push_back(u"--after-crash"_q);
	}
	process->start(PythonExecutable(), arguments);
}

} // namespace

void Start() {
	auto &state = Instance();
	if (state.started) {
		return;
	}
	state.started = true;
	PermissionsChanged() | rpl::on_next([](const QString &) {
		if (Instance().ready) {
			SyncHookPermissions();
		}
	}, state.lifetime);
	// Test builds downloaded their own Python here.
	QDir(RuntimeDir() + u"python"_q).removeRecursively();
	QFile::remove(RuntimeDir() + u"pip.whl"_q);
	state.runtime = RuntimeInstalled()
		? RuntimeState::Ready
		: RuntimeState::Missing;
	rpl::merge(
		Core::App().domain().accountsChanges(),
		Core::App().domain().activeSessionValue() | rpl::to_empty
	) | rpl::on_next([] {
		if (Instance().ready) {
			SendAccounts();
		}
	}, state.lifetime);
	QObject::connect(QCoreApplication::instance(), &QCoreApplication::aboutToQuit, [] {
		auto &state = Instance();
		if (const auto process = state.process) {
			state.process = nullptr;
			process->write("{\"cmd\": \"shutdown\"}\n");
			if (!process->waitForFinished(2000)) {
				process->kill();
			}
		}
	});
	QTimer::singleShot(kStartDelay, QCoreApplication::instance(), [] {
		auto &state = Instance();
		if (!PluginsEnabled()) {
			return;
		}
		// An older client installed fewer packages: bring them up to date.
		const auto python = PythonExecutable();
		if (state.runtime.current() == RuntimeState::Missing
			&& !python.isEmpty()
			&& QFile::exists(python)) {
			state.runtime = RuntimeState::Installing;
			InstallPackages(python);
		} else if (state.runtime.current() == RuntimeState::Ready
			&& AnyPluginEnabled()) {
			StartHost();
			// In the background: the host picks them up on the next start.
			InstallOptional(python, 0, [] {});
		}
	});
}

bool PluginsEnabled() {
	return !QFile::exists(DisabledPath());
}

void SetPluginsEnabled(bool enabled) {
	if (PluginsEnabled() == enabled) {
		return;
	}
	auto &state = Instance();
	if (enabled) {
		QFile::remove(DisabledPath());
		EnsureHost();
		Refresh();
		state.pluginsChanged.fire({});
		return;
	}
	WriteFile(DisabledPath(), QByteArray());
	if (const auto process = state.process) {
		process->write("{\"cmd\": \"shutdown\"}\n");
		QTimer::singleShot(kStopTimeout, process, [=] { process->kill(); });
	}
	state.plugins.clear();
	state.pluginsChanged.fire({});
}

RuntimeState CurrentRuntimeState() {
	return Instance().runtime.current();
}

rpl::producer<RuntimeState> RuntimeStateValue() {
	return Instance().runtime.value();
}

rpl::producer<QString> RuntimeStatusValue() {
	return Instance().status.value();
}

void InstallRuntime() {
	auto &state = Instance();
	if (state.runtime.current() == RuntimeState::Installing) {
		return;
	}
	state.runtime = RuntimeState::Installing;
	state.status = u"Looking for Python…"_q;
	QDir().mkpath(RuntimeDir());
	const auto python = FindPython();
	if (python.isEmpty()) {
		Fail(tr::ayu_PluginsPythonMissing(tr::now));
		return;
	}
	InstallPackages(python);
}

void EnsureHost() {
	StartHost();
}

bool HostRunning() {
	return Instance().process != nullptr;
}

void Request(QJsonObject command, Done done) {
	auto &state = Instance();
	if (!state.process) {
		StartHost();
	}
	if (!state.process) {
		if (done) {
			done(QJsonValue(), u"The plugin host is not running"_q);
		}
		return;
	}
	const auto id = ++state.nextId;
	command.insert(u"id"_q, id);
	if (done) {
		state.waiting.emplace(id, std::move(done));
	}
	const auto line = QJsonDocument(command).toJson(QJsonDocument::Compact)
		+ '\n';
	if (state.ready) {
		state.process->write(line);
	} else {
		state.queued.push_back(line);
	}
}

bool InstalledOnDisk(const QString &id) {
	return !id.isEmpty()
		&& !id.contains('/')
		&& !id.contains('\\')
		&& QFile::exists(DataDir() + u"installed/"_q + id + u"/komaru.json"_q);
}

void ClickMenuItem(
		not_null<Main::Session*> session,
		const QString &plugin,
		const QString &item,
		PeerData *peer,
		HistoryItem *message) {
	if (!peer && message) {
		peer = message->history()->peer.get();
	}
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"menu_click"_q);
	command.insert(u"plugin"_q, plugin);
	command.insert(u"item"_q, item);
	command.insert(u"account"_q, AccountIndex(&session->account()));
	if (peer) {
		// exteraGram passes Android dialog ids: chats and channels negative.
		const auto bare = peer->isUser()
			? qint64(peerToUser(peer->id).bare)
			: peer->isChat()
			? qint64(peerToChat(peer->id).bare)
			: qint64(peerToChannel(peer->id).bare);
		command.insert(u"dialog_id"_q, peer->isUser() ? bare : -bare);
		auto peerInfo = QJsonObject();
		if (const auto user = peer->asUser()) {
			peerInfo.insert(u"first_name"_q, user->firstName);
			peerInfo.insert(u"last_name"_q, user->lastName);
			peerInfo.insert(u"username"_q, user->username());
			peerInfo.insert(u"bot"_q, user->isBot());
		} else {
			peerInfo.insert(u"title"_q, peer->name());
			peerInfo.insert(u"username"_q, peer->username());
			peerInfo.insert(u"megagroup"_q, peer->isMegagroup());
			peerInfo.insert(u"broadcast"_q, peer->isBroadcast());
		}
		command.insert(u"peer_info"_q, peerInfo);
	} else {
		command.insert(u"dialog_id"_q, 0);
	}
	if (message) {
		command.insert(u"message_id"_q, qint64(message->id.bare));
		const auto &orig = message->originalText();
		command.insert(u"text"_q, orig.text);
		command.insert(u"entities"_q, EntitiesToJson(orig.entities));
		command.insert(u"out"_q, message->out());
		command.insert(u"date"_q, qint64(message->date()));
		if (const auto from = message->from()) {
			const auto senderBare = from->isUser()
				? qint64(peerToUser(from->id).bare)
				: from->isChat()
				? -qint64(peerToChat(from->id).bare)
				: -qint64(peerToChannel(from->id).bare);
			command.insert(u"sender_id"_q, senderBare);
		}
		if (const auto replyId = message->replyToId()) {
			command.insert(u"reply_to"_q, qint64(replyId.bare));
		}
	}
	Request(command, [](QJsonValue, QString error) {
		if (!error.isEmpty()) {
			Ui::Toast::Show(error);
		}
	});
}

void ForwardUpdates(
		not_null<Main::Session*> session,
		const MTPUpdates &updates) {
	auto &state = Instance();
	if (!state.process || !state.ready) {
		return;
	}
	// Telethon catches up on every gap it sees through the client, so only subscribers get updates.
	const auto wanted = ranges::any_of(state.plugins, [](const PluginInfo &p) {
		return p.loaded
			&& p.wantsUpdates
			&& Allowed(p, PluginAction::MessagesRead);
	});
	if (!wanted) {
		return;
	}
	auto buffer = mtpBuffer();
	updates.write(buffer);
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"updates"_q);
	command.insert(u"account"_q, AccountIndex(&session->account()));
	command.insert(u"data"_q, QString::fromLatin1(QByteArray(
		reinterpret_cast<const char*>(buffer.constData()),
		buffer.size() * sizeof(mtpPrime)).toBase64()));
	Request(std::move(command));
}

const std::vector<PluginInfo> &Plugins() {
	return Instance().plugins;
}

rpl::producer<> PluginsChanged() {
	return Instance().pluginsChanged.events();
}

rpl::producer<QString> SettingsChanged() {
	return Instance().settingsChanged.events();
}

void Refresh() {
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"list"_q);
	Request(command, [](QJsonValue result, QString error) {
		if (error.isEmpty()) {
			ParsePlugins(result);
		}
	});
}

QString LogPath() {
	return DataDir() + u"host.log"_q;
}

bool HasSendHooks() {
	for (const auto &plugin : Instance().plugins) {
		if (plugin.loaded
			&& plugin.sendHook
			&& Allowed(plugin, PluginAction::MessagesOutgoing)) {
			return true;
		}
	}
	return false;
}

namespace {

struct OutgoingJob {
	QJsonObject command;
	QString text;
	Fn<void(Outgoing)> done;
};

struct OutgoingQueue {
	std::deque<OutgoingJob> jobs;
	bool busy = false;
	uint64 serial = 0;
};

OutgoingQueue &Queue() {
	static auto result = OutgoingQueue();
	return result;
}

void RunNextOutgoing() {
	auto &queue = Queue();
	if (queue.busy || queue.jobs.empty()) {
		return;
	}
	queue.busy = true;
	const auto serial = ++queue.serial;
	const auto job = std::make_shared<OutgoingJob>(
		std::move(queue.jobs.front()));
	queue.jobs.pop_front();
	const auto finish = [=](std::optional<QJsonObject> reply) {
		auto &queue = Queue();
		if (!queue.busy || queue.serial != serial) {
			return;
		}
		queue.busy = false;
		++queue.serial;
		auto result = Outgoing{ .text = job->text };
		if (reply) {
			const auto action = reply->value(u"action"_q).toString();
			if (action == u"cancel"_q) {
				result.cancel = true;
			} else if (action == u"modify"_q) {
				result.text = reply->value(u"text"_q).toString(job->text);
				if (reply->contains(u"entities"_q)) {
					result.entities = EntitiesFromJson(
						reply->value(u"entities"_q).toArray());
					result.entitiesModified = true;
				}
			}
		}
		job->done(std::move(result));
		RunNextOutgoing();
	};
	Request(job->command, [=](QJsonValue value, QString error) {
		finish(error.isEmpty()
			? std::optional<QJsonObject>(value.toObject())
			: std::nullopt);
	});
	base::call_delayed(kSendHookTimeout, [=] { finish(std::nullopt); });
}

} // namespace

void TransformOutgoing(
		not_null<Main::Session*> session,
		int64 peer,
		const QString &text,
		const EntitiesInText &entities,
		int64 replyTo,
		Fn<void(Outgoing)> done) {
	auto &state = Instance();
	if (text.isEmpty() || !state.ready || !state.process || !HasSendHooks()) {
		done({ .text = text });
		return;
	}
	auto command = QJsonObject();
	command.insert(u"cmd"_q, u"transform_outgoing"_q);
	command.insert(u"account"_q, AccountIndex(&session->account()));
	command.insert(u"peer"_q, QString::number(peer));
	command.insert(u"text"_q, text);
	if (replyTo > 0) {
		command.insert(u"reply_to"_q, qint64(replyTo));
	}
	if (!entities.isEmpty()) {
		command.insert(u"entities"_q, EntitiesToJson(entities));
	}
	Queue().jobs.push_back({
		.command = std::move(command),
		.text = text,
		.done = std::move(done),
	});
	RunNextOutgoing();
}

} // namespace KomaruPlugins
