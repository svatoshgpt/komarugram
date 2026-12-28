// This is the source code of KomaruGram for Desktop.
#include "ayu/komaru_strings.h"

#include "lang/lang_keys.h"

namespace Komaru {
namespace {

struct Entry {
	const char *key = nullptr;
	const char16_t *en = nullptr;
	const char16_t *ru = nullptr;
};

// Add new strings here: { key, English, Russian }. Placeholders such as {name} are replaced by the caller.
constexpr Entry kStrings[] = {
	{ "translate_subtitle", u"Translate Messages", u"Перевод сообщений" },
	{ "messages_count", u"Messages", u"Сообщений" },
	{ "plugin_risk_title", u"Found in the plugin code:", u"Найдено в коде плагина:" },
	{ "plugin_risk_install", u"Install anyway", u"Всё равно установить" },
	{ "plugin_risk_secrets", u"Reads Telegram or browser data", u"Читает данные Telegram или браузера" },
	{ "plugin_risk_shell", u"Runs programs and commands", u"Запускает программы и команды" },
	{ "plugin_risk_native", u"Loads native code", u"Загружает нативный код" },
	{ "plugin_risk_hidden_code", u"Runs code built on the fly", u"Выполняет код, собранный на ходу" },
	{ "plugin_risk_keyboard", u"Reads the keyboard or mouse", u"Следит за клавиатурой или мышью" },
	{ "plugin_risk_registry", u"Changes the Windows registry", u"Меняет реестр Windows" },
	{ "plugin_risk_files", u"Deletes files or reads your folders", u"Удаляет файлы или читает ваши папки" },
	{ "plugin_risk_network", u"Goes to the internet by itself", u"Сам ходит в интернет" },
	{ "plugin_risk_unreadable", u"Code is hidden or unreadable", u"Код скрыт или не читается" },
	{ "show_messages_count", u"Messages count in profile", u"Число сообщений в профиле" },
	{ "badge_title", u"Your badge", u"Ваш значок" },
	{ "extera_badge_number", u"Badge #{number}", u"Значок #{number}" },
	{ "extera_supports", u"{name} supports exteraGram", u"{name} поддерживает exteraGram" },
	{ "badge_hint", u"Click the badge to choose any emoji.", u"Нажмите на значок, чтобы выбрать любой эмодзи." },
	{ "badge_caption", u"Caption", u"Подпись" },
	{ "badge_about", u"Everyone who clicks your badge sees the caption. {name} becomes your name, **bold** and [links](url) work.", u"Подпись видят все, кто нажмёт на ваш значок. {name} заменяется вашим именем, работают **жирный** и [ссылки](url)." },
	{ "badge_reset", u"Reset badge", u"Сбросить значок" },
	{ "badge_saved", u"Saved. Others will see it in a few minutes.", u"Сохранено. У других обновится через несколько минут." },
	{ "badge_reset_done", u"Badge reset.", u"Значок сброшен." },
	{ "hide_paid_stickers", u"Hide Premium stickers and emoji", u"Скрыть Premium-стикеры и эмодзи" },
	{ "save_as_gif", u"Save as GIF", u"Сохранить в GIF" },
	{ "save_sticker_video", u"Save as video", u"Сохранить как видео" },
	{ "save_gif_download_first", u"Download it first.", u"Сначала скачайте файл." },
	{ "save_gif_preparing", u"Converting…", u"Конвертирую…" },
	{ "save_gif_failed", u"Could not convert.", u"Не удалось конвертировать." },
	{ "ws_proxy_title", u"Telegram over WebSocket", u"Telegram через WebSocket" },
	{ "ws_proxy_subtitle", u"Like opening web.telegram.org", u"Как заход на web.telegram.org" },
	{ "ws_proxy_connecting", u"Connecting…", u"Подключение…" },
	{ "ws_proxy_unavailable", u"Unavailable", u"Недоступно" },
	{ "ws_proxy_ms", u"{ms} ms", u"{ms} мс" },
	{ "hd_photos", u"Send HD photos (2560px)", u"Отправлять фото в HD (2560px)" },
	{ "speed_boost", u"Upload & download speed boost", u"Ускорение загрузки и выгрузки" },
	{ "inline_calculator", u"Inline calculator & rates", u"Калькулятор и курсы в поле ввода" },
	{ "send_menu_translate", u"Translate in send menu", u"Перевод в меню отправки" },
	{ "gpu_gif_decode", u"Hardware media decoding (GPU)", u"Аппаратное декодирование медиа (GPU)" },
	{ "inline_calculator_currency", u"Calculator currency", u"Валюта калькулятора" },
	{ "inline_calculator_currency_auto", u"Auto", u"Авто" },
};

} // namespace

QString Text(const char *key) {
	const auto ru = Lang::Id().startsWith(u"ru"_q);
	for (const auto &entry : kStrings) {
		if (!qstrcmp(entry.key, key)) {
			return QString::fromUtf16(ru ? entry.ru : entry.en);
		}
	}
	return QString::fromLatin1(key);
}

rpl::producer<QString> TextValue(const char *key) {
	return rpl::single(rpl::empty) | rpl::then(
		Lang::Updated()
	) | rpl::map([=] {
		return Text(key);
	});
}

} // namespace Komaru
