// This is the source code of KomaruGram for Desktop.
#include "ayu/features/komaru/komaru_module.h"

#include "logs.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QCryptographicHash>
#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QFileInfo>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QLibrary>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>

#include <memory>

namespace KomaruModule {
namespace {

constexpr auto kTimeout = 20000;

#ifdef Q_OS_WIN
const auto kLibraryName = u"komaru_core.dll"_q;
const auto kManifestUrl =
	u"https://github.com/svatoshgpt/komarugram/releases/download/core-latest/core-manifest.json"_q;
#elif defined Q_OS_MACOS
const auto kLibraryName = u"libkomaru_core.dylib"_q;
const auto kManifestUrl = QString();
#else
const auto kLibraryName = u"libkomaru_core.so"_q;
const auto kManifestUrl = QString();
#endif

struct ModuleState {
	ApiTable api;
	std::unique_ptr<QLibrary> lib;
	bool initialized = false;
	bool updateChecked = false;
};

[[nodiscard]] ModuleState &State() {
	static auto result = ModuleState();
	return result;
}

[[nodiscard]] QString ModulesDir() {
	return cWorkingDir() + u"tdata/komaru_modules"_q;
}

[[nodiscard]] QNetworkAccessManager &Manager() {
	static const auto result = new QNetworkAccessManager(
		QCoreApplication::instance());
	return *result;
}

void FillStaticFallback(ApiTable &api) {
	api.version = ::komaru_core_version();
	api.dynamicLoaded = false;
	api.rateCompletionEx = &::komaru_rate_completion_ex;
	api.colorFind = &::komaru_color_find;
	api.packOwnerId = &::komaru_pack_owner_id;
	api.hwBudgetAcquire = &::komaru_hw_budget_acquire;
	api.hwBudgetRelease = &::komaru_hw_budget_release;
}

void ApplyPendingSwap(const QString &dir) {
	const auto livePath = dir + '/' + kLibraryName;
	const auto newPath = livePath + u".new"_q;
	const auto oldPath = livePath + u".old"_q;
	if (QFile::exists(oldPath)) {
		QFile::remove(oldPath);
	}
	if (!QFile::exists(newPath)) {
		return;
	}
	if (QFile::exists(livePath)) {
		QFile::rename(livePath, oldPath);
	}
	if (!QFile::rename(newPath, livePath)) {
		LOG(("KomaruModule: failed to swap %1").arg(newPath));
		if (QFile::exists(oldPath) && !QFile::exists(livePath)) {
			QFile::rename(oldPath, livePath);
		}
	} else {
		LOG(("KomaruModule: applied pending %1 update.").arg(kLibraryName));
	}
}

bool TryLoadDynamic(ModuleState &st, const QString &path) {
	if (!QFileInfo::exists(path)) {
		return false;
	}
	auto lib = std::make_unique<QLibrary>(path);
	if (!lib->load()) {
		LOG(("KomaruModule: failed to load %1: %2").arg(path, lib->errorString()));
		return false;
	}
	using VersionFn = uint32_t (*)();
	const auto abiFn = reinterpret_cast<VersionFn>(lib->resolve("komaru_core_abi_version"));
	const auto verFn = reinterpret_cast<VersionFn>(lib->resolve("komaru_core_version"));
	if (!abiFn || !verFn) {
		LOG(("KomaruModule: %1 missing ABI/version exports, skipping.").arg(path));
		lib->unload();
		return false;
	}
	const auto abi = abiFn();
	const auto ver = verFn();
	if (abi != KOMARU_CORE_ABI_VERSION) {
		LOG(("KomaruModule: %1 ABI mismatch (%2 != %3), using built-in core.")
			.arg(path)
			.arg(abi)
			.arg(KOMARU_CORE_ABI_VERSION));
		lib->unload();
		return false;
	}
	if (ver < ::komaru_core_version()) {
		LOG(("KomaruModule: %1 version %2 older than built-in %3, using built-in.")
			.arg(path)
			.arg(ver)
			.arg(::komaru_core_version()));
		lib->unload();
		return false;
	}
	const auto rateFn = reinterpret_cast<decltype(ApiTable::rateCompletionEx)>(
		lib->resolve("komaru_rate_completion_ex"));
	const auto colorFn = reinterpret_cast<decltype(ApiTable::colorFind)>(
		lib->resolve("komaru_color_find"));
	const auto packFn = reinterpret_cast<decltype(ApiTable::packOwnerId)>(
		lib->resolve("komaru_pack_owner_id"));
	const auto hwAcquireFn = reinterpret_cast<decltype(ApiTable::hwBudgetAcquire)>(
		lib->resolve("komaru_hw_budget_acquire"));
	const auto hwReleaseFn = reinterpret_cast<decltype(ApiTable::hwBudgetRelease)>(
		lib->resolve("komaru_hw_budget_release"));
	if (!rateFn || !colorFn || !packFn) {
		LOG(("KomaruModule: %1 missing required symbols, using built-in.").arg(path));
		lib->unload();
		return false;
	}
	st.api.version = ver;
	st.api.dynamicLoaded = true;
	st.api.rateCompletionEx = rateFn;
	st.api.colorFind = colorFn;
	st.api.packOwnerId = packFn;
	st.api.hwBudgetAcquire = hwAcquireFn ? hwAcquireFn : &::komaru_hw_budget_acquire;
	st.api.hwBudgetRelease = hwReleaseFn ? hwReleaseFn : &::komaru_hw_budget_release;
	st.lib = std::move(lib);
	LOG(("KomaruModule: loaded dynamic %1 v%2 (ABI %3).")
		.arg(path)
		.arg(ver)
		.arg(abi));
	return true;
}

void EnsureInitialized() {
	auto &st = State();
	if (st.initialized) {
		return;
	}
	st.initialized = true;
	FillStaticFallback(st.api);

	const auto dir = ModulesDir();
	ApplyPendingSwap(dir);

	if (!TryLoadDynamic(st, dir + '/' + kLibraryName)) {
		const auto besideExe = QCoreApplication::applicationDirPath()
			+ '/'
			+ kLibraryName;
		TryLoadDynamic(st, besideExe);
	}
	CheckForUpdates();
}

} // namespace

const ApiTable &Api() {
	EnsureInitialized();
	return State().api;
}

void CheckForUpdates() {
	auto &st = State();
	if (st.updateChecked || kManifestUrl.isEmpty()) {
		return;
	}
	st.updateChecked = true;

	auto req = QNetworkRequest(QUrl(kManifestUrl));
	req.setTransferTimeout(kTimeout);
	req.setAttribute(
		QNetworkRequest::RedirectPolicyAttribute,
		QNetworkRequest::NoLessSafeRedirectPolicy);
	req.setHeader(QNetworkRequest::UserAgentHeader, u"KomaruGram"_q);

	const auto reply = Manager().get(req);
	QObject::connect(reply, &QNetworkReply::finished, [=] {
		reply->deleteLater();
		if (reply->error() != QNetworkReply::NoError) {
			return;
		}
		const auto obj = QJsonDocument::fromJson(reply->readAll()).object();
		const auto abi = uint32_t(obj.value(u"abi"_q).toInt(0));
		const auto ver = uint32_t(obj.value(u"version"_q).toInt(0));
		const auto url = obj.value(u"url"_q).toString();
		const auto expectedSha = obj.value(u"sha256"_q).toString().trimmed().toLower();
		if (abi != KOMARU_CORE_ABI_VERSION
			|| ver <= State().api.version
			|| url.isEmpty()) {
			return;
		}
		LOG(("KomaruModule: downloading %1 v%2...").arg(kLibraryName).arg(ver));
		auto dlReq = QNetworkRequest(QUrl(url));
		dlReq.setTransferTimeout(60000);
		dlReq.setAttribute(
			QNetworkRequest::RedirectPolicyAttribute,
			QNetworkRequest::NoLessSafeRedirectPolicy);
		dlReq.setHeader(QNetworkRequest::UserAgentHeader, u"KomaruGram"_q);
		const auto dlReply = Manager().get(dlReq);
		QObject::connect(dlReply, &QNetworkReply::finished, [=] {
			dlReply->deleteLater();
			if (dlReply->error() != QNetworkReply::NoError) {
				LOG(("KomaruModule: download failed: %1").arg(dlReply->errorString()));
				return;
			}
			const auto data = dlReply->readAll();
			if (data.size() < 4096) {
				return;
			}
			if (!expectedSha.isEmpty()) {
				const auto actualSha = QString::fromLatin1(
					QCryptographicHash::hash(data, QCryptographicHash::Sha256).toHex());
				if (actualSha != expectedSha) {
					LOG(("KomaruModule: sha256 mismatch, discarding update."));
					return;
				}
			}
			const auto dir = ModulesDir();
			QDir().mkpath(dir);
			const auto newPath = dir + '/' + kLibraryName + u".new"_q;
			QFile out(newPath);
			if (out.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
				out.write(data);
				out.close();
				LOG(("KomaruModule: staged %1 v%2 for next launch.")
					.arg(kLibraryName)
					.arg(ver));
			}
		});
	});
}

} // namespace KomaruModule
