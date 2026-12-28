// This is the source code of KomaruGram for Desktop.
//
// Thin Qt network/settings bridge for the Rust inline calculator and currency/
// unit converter in Telegram/rust/komaru_core/src/rates.rs.
#include "ayu/features/komaru/crypto_rates.h"

#include "ayu/ayu_settings.h"
#include "ayu/features/komaru/komaru_module.h"

#include <komaru_core.h>

#include <QtCore/QCoreApplication>
#include <QtCore/QHash>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QLocale>
#include <QtCore/QSet>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>

#include <rpl/event_stream.h>

#include <algorithm>
#include <cmath>
#include <optional>

namespace KomaruCryptoRates {
namespace {

constexpr auto kRefreshAfter = crl::time(5 * 60 * 1000);
constexpr auto kRetryAfter = crl::time(30 * 1000);
constexpr auto kTimeout = 15000;
constexpr auto kStarsUsdRate = 0.013; // $13 per 1000 Telegram Stars

const auto kFiatUrl =
	u"https://cdn.jsdelivr.net/npm/@fawazahmed0/currency-api@latest/v1/currencies/usd.json"_q;
const auto kCryptoUrl =
	u"https://api.coingecko.com/api/v3/simple/price"
	"?ids=the-open-network,notcoin,bitcoin,ethereum,solana,tether,usd-coin,"
	"litecoin,dogecoin,ripple,tron,binancecoin,cardano,monero"
	"&vs_currencies=usd"_q;

struct RatesState {
	QHash<QString, double> usdRates; // CODE -> USD price of 1 unit
	crl::time loaded = 0;
	crl::time requested = 0;
	int pendingRequests = 0;
	rpl::event_stream<> updated;
};

[[nodiscard]] RatesState &Instance() {
	static auto result = RatesState();
	return result;
}

[[nodiscard]] QNetworkAccessManager &Manager() {
	static const auto result = new QNetworkAccessManager(
		QCoreApplication::instance());
	return *result;
}

void RequestRates() {
	auto &state = Instance();
	const auto now = crl::now();
	if (state.pendingRequests > 0
		|| (state.loaded && now - state.loaded < kRefreshAfter)
		|| (state.requested && now - state.requested < kRetryAfter)) {
		return;
	}
	state.pendingRequests = 2;
	state.requested = now;
	LOG(("Komaru Rates: requesting jsDelivr + CoinGecko rates."));

	auto makeReq = [](const QString &url) {
		auto request = QNetworkRequest(QUrl(url));
		request.setTransferTimeout(kTimeout);
		request.setHeader(QNetworkRequest::UserAgentHeader, u"KomaruGram"_q);
		return request;
	};

	// 1. jsDelivr Currency API (200+ fiat currencies + base crypto)
	const auto fiatReply = Manager().get(makeReq(kFiatUrl));
	QObject::connect(fiatReply, &QNetworkReply::finished, [=] {
		fiatReply->deleteLater();
		auto &st = Instance();
		st.pendingRequests = std::max(0, st.pendingRequests - 1);
		if (fiatReply->error() != QNetworkReply::NoError) {
			LOG(("Komaru Rates Fiat Error: %1").arg(fiatReply->errorString()));
			return;
		}
		const auto root = QJsonDocument::fromJson(fiatReply->readAll()).object();
		const auto usdObj = root.value(u"usd"_q).toObject();
		if (usdObj.isEmpty()) {
			LOG(("Komaru Rates Fiat Error: empty response."));
			return;
		}
		st.usdRates.insert(u"USD"_q, 1.0);
		st.usdRates.insert(u"XTR"_q, kStarsUsdRate);
		static const QSet<QString> kLiveCrypto = {
			u"TON"_q, u"GRAM"_q, u"NOT"_q, u"BTC"_q, u"ETH"_q, u"SOL"_q,
			u"USDT"_q, u"USDC"_q, u"LTC"_q, u"DOGE"_q, u"XRP"_q, u"TRX"_q,
			u"BNB"_q, u"ADA"_q, u"XMR"_q,
		};
		for (auto it = usdObj.constBegin(); it != usdObj.constEnd(); ++it) {
			const auto perUsd = it.value().toDouble();
			if (perUsd > 0.0 && std::isfinite(perUsd)) {
				const auto code = it.key().toUpper();
				if (!kLiveCrypto.contains(code) || !st.usdRates.contains(code)) {
					st.usdRates.insert(code, 1.0 / perUsd);
				}
			}
		}
		st.loaded = crl::now();
		LOG(("Komaru Rates: loaded %1 fiat/base currencies.").arg(st.usdRates.size()));
		st.updated.fire({});
	});

	// 2. CoinGecko live crypto prices
	const auto cryptoReply = Manager().get(makeReq(kCryptoUrl));
	QObject::connect(cryptoReply, &QNetworkReply::finished, [=] {
		cryptoReply->deleteLater();
		auto &st = Instance();
		st.pendingRequests = std::max(0, st.pendingRequests - 1);
		if (cryptoReply->error() != QNetworkReply::NoError) {
			LOG(("Komaru Rates Crypto Error: %1").arg(cryptoReply->errorString()));
			return;
		}
		const auto root = QJsonDocument::fromJson(cryptoReply->readAll()).object();
		if (root.isEmpty()) {
			return;
		}
		static const std::pair<const char*, const char*> kMap[] = {
			{ "the-open-network", "TON" },
			{ "notcoin", "NOT" },
			{ "bitcoin", "BTC" },
			{ "ethereum", "ETH" },
			{ "solana", "SOL" },
			{ "tether", "USDT" },
			{ "usd-coin", "USDC" },
			{ "litecoin", "LTC" },
			{ "dogecoin", "DOGE" },
			{ "ripple", "XRP" },
			{ "tron", "TRX" },
			{ "binancecoin", "BNB" },
			{ "cardano", "ADA" },
			{ "monero", "XMR" },
		};
		st.usdRates.insert(u"USD"_q, 1.0);
		st.usdRates.insert(u"XTR"_q, kStarsUsdRate);
		for (const auto &[cgId, code] : kMap) {
			const auto usd = root.value(QString::fromLatin1(cgId))
				.toObject().value(u"usd"_q).toDouble();
			if (usd > 0.0 && std::isfinite(usd)) {
				const auto key = QString::fromLatin1(code);
				st.usdRates.insert(key, usd);
				if (key == u"TON"_q) {
					st.usdRates.insert(u"GRAM"_q, usd);
				}
			}
		}
		st.loaded = crl::now();
		LOG(("Komaru Rates: loaded live crypto prices."));
		st.updated.fire({});
	});
}

[[nodiscard]] std::optional<double> UsdRate(const QString &code) {
	if (code == u"XTR"_q) {
		return kStarsUsdRate;
	}
	const auto &st = Instance();
	const auto key = (code == u"GRAM"_q) ? u"TON"_q : code;
	const auto it = st.usdRates.constFind(key);
	if (it != st.usdRates.constEnd() && *it > 0.0) {
		RequestRates();
		return *it;
	}
	RequestRates();
	return std::nullopt;
}

double LookupRateCallback(
		void *,
		const char *src,
		size_t srcSize,
		const char *dst,
		size_t dstSize) {
	const auto from = QString::fromUtf8(src, int(srcSize)).toUpper();
	const auto to = QString::fromUtf8(dst, int(dstSize)).toUpper();
	if (from == to) {
		return 1.0;
	}
	const auto fromUsd = UsdRate(from);
	const auto toUsd = UsdRate(to);
	if (!fromUsd || !toUsd || *toUsd == 0.0) {
		return 0.0;
	}
	return (*fromUsd) / (*toUsd);
}

[[nodiscard]] QString ResolveDefaultCurrency() {
	const auto custom = AyuSettings::getInstance()
		.inlineCalculatorCurrency()
		.trimmed()
		.toUpper();
	if (!custom.isEmpty()) {
		return custom;
	}
	switch (QLocale::system().territory()) {
	case QLocale::Russia: return u"RUB"_q;
	case QLocale::Ukraine: return u"UAH"_q;
	case QLocale::Kazakhstan: return u"KZT"_q;
	case QLocale::Belarus: return u"BYN"_q;
	case QLocale::Uzbekistan: return u"UZS"_q;
	case QLocale::Kyrgyzstan: return u"KGS"_q;
	case QLocale::Georgia: return u"GEL"_q;
	case QLocale::Armenia: return u"AMD"_q;
	case QLocale::Azerbaijan: return u"AZN"_q;
	case QLocale::Turkey: return u"TRY"_q;
	case QLocale::Poland: return u"PLN"_q;
	case QLocale::UnitedKingdom: return u"GBP"_q;
	case QLocale::UnitedStates: return u"USD"_q;
	case QLocale::Germany:
	case QLocale::France:
	case QLocale::Italy:
	case QLocale::Spain:
	case QLocale::Netherlands:
	case QLocale::Austria:
	case QLocale::Belgium:
	case QLocale::Finland:
	case QLocale::Estonia:
	case QLocale::Latvia:
	case QLocale::Lithuania: return u"EUR"_q;
	default: return QString(); // Let Rust fall back by script (RUB/USD)
	}
}

[[nodiscard]] bool IsImperialSystem() {
	return (QLocale::system().measurementSystem() == QLocale::ImperialUSSystem);
}

} // namespace

QString Completion(const QString &text) {
	if (!AyuSettings::getInstance().inlineCalculator()) {
		return QString();
	}
	const auto queryUtf8 = text.toUtf8();
	const auto defaultCurUtf8 = ResolveDefaultCurrency().toUtf8();
	char out[256];
	const auto len = KomaruModule::Api().rateCompletionEx(
		queryUtf8.constData(),
		size_t(queryUtf8.size()),
		defaultCurUtf8.constData(),
		size_t(defaultCurUtf8.size()),
		IsImperialSystem() ? 1 : 0,
		&LookupRateCallback,
		nullptr,
		out,
		sizeof(out));
	return (len > 0 && len <= sizeof(out))
		? QString::fromUtf8(out, int(len))
		: QString();
}

rpl::producer<> Updated() {
	return Instance().updated.events();
}

} // namespace KomaruCryptoRates
