// This is the source code of KomaruGram for Desktop.
//
// Native built-in MTProto-over-WebSocket proxy: accepts local Obfuscated2
// connections from Telegram Desktop on 127.0.0.1 and bridges them directly to
// Telegram's own web client endpoints (wss://kws{dc}.web.telegram.org/apiws)
// using Core::WebSocketClient + OpenSSL AES-256-CTR. Zero Python required.
#include "ayu/features/komaru/komaru_ws_proxy.h"

#include "core/application.h"
#include "core/core_settings.h"
#include "core/websocket_client.h"
#include "mtproto/mtproto_proxy_data.h"
#include "settings.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QCryptographicHash>
#include <QtCore/QDir>
#include <QtCore/QElapsedTimer>
#include <QtCore/QFile>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QPointer>
#include <QtCore/QRegularExpression>
#include <QtCore/QTimer>
#include <QtCore/QUrl>
#include <QtNetwork/QHostAddress>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>
#include <QtNetwork/QTcpServer>
#include <QtNetwork/QTcpSocket>

#include <openssl/evp.h>
#include <openssl/rand.h>

#include <algorithm>
#include <array>
#include <cstring>

namespace KomaruWsProxy {
namespace {

constexpr auto kPingUrl = "https://kws2.web.telegram.org/apiws";
constexpr auto kPingTimeoutMs = 8000;
constexpr auto kUpstreamAttemptTimeoutMs = 5000;
constexpr auto kUpstreamSyncUrl =
	"https://raw.githubusercontent.com/Flowseal/tg-ws-proxy/main/proxy/tg_ws_proxy.py";
constexpr auto kSyncIntervalMs = crl::time(6 * 60 * 60 * 1000);
constexpr auto kMaxWsChunkSize = qsizetype(32 * 1024);
constexpr auto kMaxPendingBytes = qsizetype(16 * 1024 * 1024);
constexpr auto kWebOrigin = "https://web.telegram.org";

struct EndpointConfig {
	QString wsPath = u"/apiws"_q;
	QString wsDomainSuffix = u"web.telegram.org"_q;
	QString wsPrefix = u"kws"_q;
	QString mediaSuffix = u"-1"_q;
	std::array<QString, 5> preferredMediaHosts;
	bool enabled = false;
	crl::time lastSynced = 0;
	bool loaded = false;
	bool syncing = false;
};

EndpointConfig &Config() {
	static auto result = EndpointConfig();
	return result;
}

[[nodiscard]] QString ConfigPath() {
	return cWorkingDir() + u"tdata/komaru_ws_proxy.json"_q;
}

void LoadConfigIfNeeded() {
	auto &cfg = Config();
	if (cfg.loaded) {
		return;
	}
	cfg.loaded = true;
	auto file = QFile(ConfigPath());
	if (!file.open(QIODevice::ReadOnly)) {
		return;
	}
	const auto root = QJsonDocument::fromJson(file.readAll()).object();
	if (const auto v = root.value(u"wsPath"_q).toString(); !v.isEmpty()) {
		cfg.wsPath = v;
	}
	if (const auto v = root.value(u"wsDomainSuffix"_q).toString(); !v.isEmpty()) {
		cfg.wsDomainSuffix = v;
	}
	if (const auto v = root.value(u"wsPrefix"_q).toString(); !v.isEmpty()) {
		cfg.wsPrefix = v;
	}
	if (const auto v = root.value(u"mediaSuffix"_q).toString(); !v.isEmpty()) {
		cfg.mediaSuffix = v;
	}
	cfg.enabled = root.value(u"enabled"_q).toBool(false);
}

void SaveConfig() {
	const auto &cfg = Config();
	QDir().mkpath(cWorkingDir() + u"tdata"_q);
	auto file = QFile(ConfigPath());
	if (!file.open(QIODevice::WriteOnly)) {
		return;
	}
	const auto root = QJsonObject{
		{ u"wsPath"_q, cfg.wsPath },
		{ u"wsDomainSuffix"_q, cfg.wsDomainSuffix },
		{ u"wsPrefix"_q, cfg.wsPrefix },
		{ u"mediaSuffix"_q, cfg.mediaSuffix },
		{ u"enabled"_q, cfg.enabled },
	};
	file.write(QJsonDocument(root).toJson(QJsonDocument::Compact));
}

[[nodiscard]] QStringList CandidateHosts(int absDc, bool isMedia) {
	LoadConfigIfNeeded();
	const auto &cfg = Config();
	static const std::array<QLatin1String, 5> kNamedDcs = {
		QLatin1String("pluto"),
		QLatin1String("venus"),
		QLatin1String("aurora"),
		QLatin1String("vesta"),
		QLatin1String("flora"),
	};
	const auto dc = std::clamp(absDc, 1, 5);
	const auto named = QString::fromLatin1(kNamedDcs[dc - 1]);
	const auto kwsBase = u"%1%2.%3"_q.arg(cfg.wsPrefix).arg(dc).arg(cfg.wsDomainSuffix);
	const auto kwsMedia = u"%1%2%3.%4"_q
		.arg(cfg.wsPrefix)
		.arg(dc)
		.arg(cfg.mediaSuffix)
		.arg(cfg.wsDomainSuffix);
	const auto namedBase = u"%1.%2"_q.arg(named).arg(cfg.wsDomainSuffix);
	const auto namedMedia = u"%1%2.%3"_q.arg(named).arg(cfg.mediaSuffix).arg(cfg.wsDomainSuffix);

	auto hosts = QStringList();
	if (isMedia) {
		hosts << kwsMedia << kwsBase << namedMedia << namedBase;
	} else {
		hosts << kwsBase << kwsMedia << namedBase;
	}
	hosts.removeDuplicates();
	return hosts;
}

QNetworkAccessManager &Network();

void SyncUpstreamConfig() {
	LoadConfigIfNeeded();
	auto &cfg = Config();
	const auto now = crl::now();
	if (cfg.syncing || (cfg.lastSynced && (now - cfg.lastSynced < kSyncIntervalMs))) {
		return;
	}
	cfg.syncing = true;
	auto request = QNetworkRequest(QUrl(QString::fromLatin1(kUpstreamSyncUrl)));
	request.setTransferTimeout(kPingTimeoutMs);
	request.setHeader(QNetworkRequest::UserAgentHeader, u"KomaruGram"_q);
	const auto reply = Network().get(request);
	QObject::connect(reply, &QNetworkReply::finished, [reply] {
		auto &cfg = Config();
		cfg.syncing = false;
		if (reply->error() == QNetworkReply::NoError) {
			const auto body = QString::fromUtf8(reply->readAll());
			// Extract ws path (e.g. "/apiws") and domain suffix (e.g. "web.telegram.org")
			// from Flowseal/tg-ws-proxy source if upstream ever updates them.
			static const auto pathRe = QRegularExpression(u"(/apiws[a-zA-Z0-9_-]*)"_q);
			static const auto domainRe = QRegularExpression(
				u"([a-z]+)\\{?dc\\}?[-0-9]*\\.(web\\.telegram\\.org|telegram\\.org)"_q);
			if (const auto m = pathRe.match(body); m.hasMatch()) {
				cfg.wsPath = m.captured(1);
			}
			if (const auto m = domainRe.match(body); m.hasMatch()) {
				cfg.wsPrefix = m.captured(1);
				cfg.wsDomainSuffix = m.captured(2);
			}
			cfg.lastSynced = crl::now();
			SaveConfig();
		}
		reply->deleteLater();
	});
}

class AesCtr final {
public:
	AesCtr() = default;
	~AesCtr() {
		reset();
	}

	AesCtr(const AesCtr &) = delete;
	AesCtr &operator=(const AesCtr &) = delete;

	bool init(const uchar *key32, const uchar *iv16) {
		reset();
		_ctx = EVP_CIPHER_CTX_new();
		if (!_ctx) {
			return false;
		}
		if (EVP_EncryptInit_ex(_ctx, EVP_aes_256_ctr(), nullptr, key32, iv16) != 1) {
			reset();
			return false;
		}
		return true;
	}

	QByteArray process(const QByteArray &in) {
		if (!_ctx || in.isEmpty()) {
			return QByteArray();
		}
		auto out = QByteArray(in.size(), Qt::Uninitialized);
		auto outLen = 0;
		EVP_EncryptUpdate(
			_ctx,
			reinterpret_cast<uchar*>(out.data()),
			&outLen,
			reinterpret_cast<const uchar*>(in.constData()),
			in.size());
		out.resize(outLen);
		return out;
	}

private:
	void reset() {
		if (_ctx) {
			EVP_CIPHER_CTX_free(_ctx);
			_ctx = nullptr;
		}
	}

	EVP_CIPHER_CTX *_ctx = nullptr;
};

[[nodiscard]] bool IsForbiddenPrefix(const uchar *b) {
	if (b[0] == 0xef) {
		return true;
	}
	const auto eq4 = [&](uchar a0, uchar a1, uchar a2, uchar a3) {
		return b[0] == a0 && b[1] == a1 && b[2] == a2 && b[3] == a3;
	};
	if (eq4(0x48, 0x45, 0x41, 0x44) // HEAD
		|| eq4(0x50, 0x4f, 0x53, 0x54) // POST
		|| eq4(0x47, 0x45, 0x54, 0x20) // GET 
		|| eq4(0xee, 0xee, 0xee, 0xee)
		|| eq4(0xdd, 0xdd, 0xdd, 0xdd)
		|| eq4(0x16, 0x03, 0x01, 0x02)) {
		return true;
	}
	return (b[4] == 0 && b[5] == 0 && b[6] == 0 && b[7] == 0);
}

class ProxySession final : public QObject {
public:
	ProxySession(QTcpSocket *client, const QByteArray &secret16, QObject *parent)
	: QObject(parent)
	, _client(client)
	, _secret(secret16) {
		_client->setParent(this);
		_client->setSocketOption(QAbstractSocket::LowDelayOption, 1);

		_upstreamTimer.setSingleShot(true);
		connect(&_upstreamTimer, &QTimer::timeout, this, [=] {
			retryUpstream();
		});
		connect(_client, &QTcpSocket::readyRead, this, [=] {
			onClientData();
		});
		connect(_client, &QTcpSocket::disconnected, this, [=] {
			closeAll();
		});
		connect(_client, &QAbstractSocket::errorOccurred, this, [=] {
			closeAll();
		});

		if (_client->bytesAvailable() > 0) {
			onClientData();
		}
	}

private:
	void onClientData() {
		if (_closed || !_client) {
			return;
		}
		const auto chunk = _client->readAll();
		if (chunk.isEmpty()) {
			return;
		}
		if (!_handshakeDone) {
			_initBuf.append(chunk);
			if (_initBuf.size() < 64) {
				return;
			}
			const auto init = _initBuf.left(64);
			const auto extra = _initBuf.mid(64);
			_initBuf.clear();
			if (!handleClientInit(init)) {
				closeAll();
				return;
			}
			_handshakeDone = true;
			if (!extra.isEmpty()) {
				forwardClientToUpstream(extra);
			}
			return;
		}
		forwardClientToUpstream(chunk);
	}

	bool handleClientInit(const QByteArray &init) {
		// Derive client->proxy decryption key/iv and proxy->client encryption key/iv.
		auto decSeed = init.mid(8, 32);
		decSeed.append(_secret);
		const auto decKey = QCryptographicHash::hash(
			decSeed,
			QCryptographicHash::Sha256);
		const auto decIv = init.mid(40, 16);

		auto rev = init.mid(8, 48);
		std::reverse(rev.begin(), rev.end());
		auto encSeed = rev.left(32);
		encSeed.append(_secret);
		const auto encKey = QCryptographicHash::hash(
			encSeed,
			QCryptographicHash::Sha256);
		const auto encIv = rev.mid(32, 16);

		if (!_clientDec.init(
				reinterpret_cast<const uchar*>(decKey.constData()),
				reinterpret_cast<const uchar*>(decIv.constData()))
			|| !_clientEnc.init(
				reinterpret_cast<const uchar*>(encKey.constData()),
				reinterpret_cast<const uchar*>(encIv.constData()))) {
			return false;
		}

		// Advance clientDec past the 64-byte obfuscated2 header.
		const auto decrypted = _clientDec.process(init);
		if (decrypted.size() != 64) {
			return false;
		}
		_tag = decrypted.mid(56, 4);
		_rawDc = qint16(
			uchar(decrypted[60]) | (uchar(decrypted[61]) << 8));
		auto absDc = std::abs(int(_rawDc));
		if (absDc == 203) {
			absDc = 2;
		}
		if (absDc < 1 || absDc > 5) {
			absDc = 2;
		}
		const auto isMedia = (_rawDc < 0);
		_candidateHosts = CandidateHosts(absDc, isMedia);
		if (isMedia) {
			_mediaDcIndex = absDc - 1;
			const auto &preferred = Config().preferredMediaHosts[_mediaDcIndex];
			if (_candidateHosts.removeOne(preferred)) {
				_candidateHosts.push_front(preferred);
			}
		}
		_hostIndex = 0;

		return connectNextHost();
	}

	bool connectNextHost() {
		if (_closed || _hostIndex >= _candidateHosts.size()) {
			return false;
		}
		const auto wsHost = _candidateHosts[_hostIndex++];

		// Build fresh 64-byte upstream Obfuscated2 init packet for web.telegram.org.
		auto upInit = QByteArray(64, Qt::Uninitialized);
		do {
			RAND_bytes(reinterpret_cast<uchar*>(upInit.data()), 64);
		} while (IsForbiddenPrefix(reinterpret_cast<const uchar*>(upInit.constData())));
		std::memcpy(upInit.data() + 56, _tag.constData(), 4);
		upInit[60] = char(_rawDc & 0xFF);
		upInit[61] = char((_rawDc >> 8) & 0xFF);

		const auto upEncKey = upInit.mid(8, 32);
		const auto upEncIv = upInit.mid(40, 16);
		auto upRev = upInit.mid(8, 48);
		std::reverse(upRev.begin(), upRev.end());
		const auto upDecKey = upRev.left(32);
		const auto upDecIv = upRev.mid(32, 16);

		if (!_upEnc.init(
				reinterpret_cast<const uchar*>(upEncKey.constData()),
				reinterpret_cast<const uchar*>(upEncIv.constData()))
			|| !_upDec.init(
				reinterpret_cast<const uchar*>(upDecKey.constData()),
				reinterpret_cast<const uchar*>(upDecIv.constData()))) {
			return false;
		}

		const auto upEncrypted = _upEnc.process(upInit);
		if (upEncrypted.size() != 64) {
			return false;
		}
		_upInitPacket = upInit;
		std::memcpy(_upInitPacket.data() + 56, upEncrypted.constData() + 56, 8);

		if (_ws) {
			_ws->onConnected = nullptr;
			_ws->onBinary = nullptr;
			_ws->onClosed = nullptr;
			_ws->close();
			_ws->deleteLater();
			_ws = nullptr;
		}
		_wsConnected = false;

		_ws = new Core::WebSocketClient(this);
		_ws->onConnected = [=] {
			if (_closed || !_ws) {
				return;
			}
			_upstreamTimer.stop();
			_wsConnected = true;
			_ws->sendBinary(_upInitPacket);
			_upInitPacket.clear();
			for (const auto &plain : _replayPlain) {
				sendEncryptedChunked(plain);
			}
		};
		_ws->onBinary = [=](QByteArray payload) {
			if (_closed || !_client || payload.isEmpty()) {
				return;
			}
			if (!_gotUpstreamData) {
				_upstreamTimer.stop();
				_gotUpstreamData = true;
				if (_mediaDcIndex >= 0) {
					Config().preferredMediaHosts[_mediaDcIndex] = wsHost;
				}
				_replayPlain.clear();
				_pendingBytes = 0;
			}
			const auto plain = _upDec.process(payload);
			const auto out = _clientEnc.process(plain);
			if (!out.isEmpty()) {
				_client->write(out);
			}
		};
		_ws->onClosed = [=] {
			retryUpstream();
		};
		_upstreamTimer.start(kUpstreamAttemptTimeoutMs);
		_ws->connectTo(
			wsHost,
			443,
			Config().wsPath,
			u"binary"_q,
			QString::fromLatin1(kWebOrigin));
		return true;
	}

	void retryUpstream() {
		_upstreamTimer.stop();
		if (!_closed && !_gotUpstreamData) {
			if (_mediaDcIndex >= 0) {
				auto &preferred = Config().preferredMediaHosts[_mediaDcIndex];
				if (preferred == _candidateHosts[_hostIndex - 1]) {
					preferred.clear();
				}
			}
			if (connectNextHost()) {
				return;
			}
		}
		closeAll();
	}

	void sendEncryptedChunked(const QByteArray &plain) {
		if (!_wsConnected || !_ws || plain.isEmpty()) {
			return;
		}
		if (!_gotUpstreamData && !_upstreamTimer.isActive()) {
			_upstreamTimer.start(kUpstreamAttemptTimeoutMs);
		}
		for (qsizetype offset = 0; offset < plain.size(); offset += kMaxWsChunkSize) {
			const auto slice = plain.mid(
				offset,
				std::min(kMaxWsChunkSize, plain.size() - offset));
			const auto encrypted = _upEnc.process(slice);
			if (!encrypted.isEmpty()) {
				_ws->sendBinary(encrypted);
			}
		}
	}

	void forwardClientToUpstream(const QByteArray &chunk) {
		const auto plain = _clientDec.process(chunk);
		if (plain.isEmpty()) {
			return;
		}
		if (!_gotUpstreamData) {
			_pendingBytes += plain.size();
			if (_pendingBytes > kMaxPendingBytes) {
				closeAll();
				return;
			}
			_replayPlain.push_back(plain);
		}
		if (_wsConnected && _ws) {
			sendEncryptedChunked(plain);
		}
	}

	void closeAll() {
		if (_closed) {
			return;
		}
		_closed = true;
		_upstreamTimer.stop();
		if (_ws) {
			_ws->onConnected = nullptr;
			_ws->onBinary = nullptr;
			_ws->onClosed = nullptr;
			_ws->close();
		}
		if (_client) {
			_client->disconnect(this);
			_client->close();
		}
		deleteLater();
	}

	QPointer<QTcpSocket> _client;
	QPointer<Core::WebSocketClient> _ws;
	QTimer _upstreamTimer;
	QByteArray _secret;
	QByteArray _initBuf;
	QByteArray _tag;
	qint16 _rawDc = 0;
	int _mediaDcIndex = -1;
	QStringList _candidateHosts;
	qsizetype _hostIndex = 0;
	QByteArray _upInitPacket;
	std::vector<QByteArray> _replayPlain;
	qsizetype _pendingBytes = 0;
	AesCtr _clientDec;
	AesCtr _clientEnc;
	AesCtr _upEnc;
	AesCtr _upDec;
	bool _handshakeDone = false;
	bool _wsConnected = false;
	bool _gotUpstreamData = false;
	bool _closed = false;
};

struct State {
	QPointer<QTcpServer> server;
	QString host;
	uint32 port = 0;
	QByteArray secret16;
	rpl::event_stream<> changed;
};

State &Instance() {
	static auto result = State();
	return result;
}

QNetworkAccessManager &Network() {
	static const auto result = new QNetworkAccessManager(
		QCoreApplication::instance());
	return *result;
}

} // namespace

void Start() {
	LoadConfigIfNeeded();
	const auto &proxySettings = Core::App().settings().proxy();
	const auto &selected = proxySettings.selected();
	const auto legacyWsSelected = proxySettings.isEnabled()
		&& (selected.type == MTP::ProxyData::Type::Mtproto)
		&& (selected.host == u"127.0.0.1"_q)
		&& !ranges::contains(proxySettings.list(), selected);
	if (Config().enabled || legacyWsSelected) {
		Enable();
	}
}

bool IsActive() {
	const auto &state = Instance();
	if (!state.server || !state.port || state.host.isEmpty()) {
		return false;
	}
	const auto &proxySettings = Core::App().settings().proxy();
	if (!proxySettings.isEnabled()) {
		return false;
	}
	const auto &selected = proxySettings.selected();
	return (selected.type == MTP::ProxyData::Type::Mtproto)
		&& (selected.host == state.host)
		&& (selected.port == state.port);
}

bool IsConnecting() {
	return false;
}

void Enable(Fn<void(QString error)> done) {
	SyncUpstreamConfig();
	auto &state = Instance();
	if (!state.server) {
		state.secret16 = QByteArray(16, Qt::Uninitialized);
		RAND_bytes(reinterpret_cast<uchar*>(state.secret16.data()), 16);

		auto server = new QTcpServer(QCoreApplication::instance());
		if (!server->listen(QHostAddress::LocalHost, 0)) {
			const auto err = server->errorString();
			server->deleteLater();
			if (done) {
				done(err.isEmpty() ? u"Failed to bind local WebSocket proxy"_q : err);
			}
			return;
		}
		QObject::connect(server, &QTcpServer::newConnection, server, [server] {
			const auto secret = Instance().secret16;
			while (const auto client = server->nextPendingConnection()) {
				new ProxySession(client, secret, server);
			}
		});
		state.server = server;
		state.host = u"127.0.0.1"_q;
		state.port = uint32(server->serverPort());
	}

	auto proxy = MTP::ProxyData();
	proxy.type = MTP::ProxyData::Type::Mtproto;
	proxy.host = state.host;
	proxy.port = state.port;
	proxy.password = u"dd"_q + QString::fromLatin1(state.secret16.toHex());

	LoadConfigIfNeeded();
	Config().enabled = true;
	SaveConfig();

	Core::App().setCurrentProxy(
		proxy,
		MTP::ProxyData::Settings::Enabled);
	Core::App().saveSettingsDelayed();
	state.changed.fire({});
	if (done) {
		done(QString());
	}
}

void Disable() {
	LoadConfigIfNeeded();
	if (Config().enabled) {
		Config().enabled = false;
		SaveConfig();
	}
	auto &state = Instance();
	if (!state.server && !state.port) {
		return;
	}
	if (state.server) {
		state.server->close();
		state.server->deleteLater();
		state.server = nullptr;
	}
	state.port = 0;
	state.host.clear();
	state.secret16.clear();
	state.changed.fire({});
}

void Ping(Fn<void(int ms)> done) {
	if (!done) {
		return;
	}
	auto request = QNetworkRequest(QUrl(QString::fromLatin1(kPingUrl)));
	request.setTransferTimeout(kPingTimeoutMs);
	request.setHeader(QNetworkRequest::UserAgentHeader, u"KomaruGram"_q);

	auto timer = std::make_shared<QElapsedTimer>();
	timer->start();

	const auto reply = Network().head(request);
	QObject::connect(reply, &QNetworkReply::finished, [reply, timer, done = std::move(done)] {
		const auto status = reply->attribute(
			QNetworkRequest::HttpStatusCodeAttribute).toInt();
		const auto elapsed = int(timer->elapsed());
		const auto reachable = (status > 0)
			|| (reply->error() == QNetworkReply::NoError);
		reply->deleteLater();
		done(reachable ? std::max(1, elapsed) : -1);
	});
}

rpl::producer<> StateChanged() {
	return Instance().changed.events();
}

} // namespace KomaruWsProxy
