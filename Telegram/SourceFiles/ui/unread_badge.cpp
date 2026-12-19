/*
This file is part of Telegram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "ui/unread_badge.h"

#include "data/stickers/data_custom_emoji.h"
#include "data/data_emoji_statuses.h"
#include "data/data_peer.h"
#include "data/data_session.h"
#include "data/data_user.h"
#include "lang/lang_keys.h"
#include "main/main_session.h"
#include "ui/text/text_custom_emoji.h"
#include "ui/painter.h"
#include "ui/power_saving.h"
#include "ui/rect.h"
#include "ui/unread_badge_paint.h"

#include "styles/style_dialogs.h"

// AyuGram includes
#include "ayu/ayu_settings.h"
#include "ayu/features/komaru/komaru_badges.h"
#include "base/timer.h"
#include "ayu/utils/telegram_helpers.h"
#include "styles/style_info.h"


namespace Ui {
namespace {

constexpr auto kPlayStatusLimit = 12;

// Our statuses stand in a row, so each gets the same gap before it.
[[nodiscard]] int CustomStatusSize() {
	return Data::FrameSizeFromTag(Data::CustomEmojiSizeTag::Normal)
		/ style::DevicePixelRatio();
}

[[nodiscard]] int CustomStatusWidth() {
	return st::dialogsPeerStatusSkip + CustomStatusSize();
}

[[nodiscard]] QRect CustomStatusRect(const PeerBadge::Descriptor &descriptor) {
	const auto name = descriptor.rectForName;
	const auto size = CustomStatusSize();
	const auto left = name.x()
		+ std::min(descriptor.nameWidth, name.width() - CustomStatusWidth());
	return style::rtlrect(
		left + st::dialogsPeerStatusSkip,
		name.y() + (name.height() - size) / 2,
		size,
		size,
		descriptor.outerWidth);
}
constexpr auto kBotVerifiedScale = 0.88;
constexpr auto kKomaruPlayDuration = crl::time(4000);

class ScaledBotVerifiedEmoji final : public Ui::Text::CustomEmoji {
public:
	ScaledBotVerifiedEmoji(
		std::unique_ptr<Ui::Text::CustomEmoji> wrapped,
		int innerSize,
		int outerSize);

	int width() override;
	QString entityData() override;
	void paint(QPainter &p, const Context &context) override;
	void unload() override;
	bool ready() override;
	bool readyInDefaultState() override;

private:
	const std::unique_ptr<Ui::Text::CustomEmoji> _wrapped;
	const int _innerSize = 0;
	const int _outerSize = 0;
	QImage _frame;
	QColor _frameColor;

};

ScaledBotVerifiedEmoji::ScaledBotVerifiedEmoji(
	std::unique_ptr<Ui::Text::CustomEmoji> wrapped,
	int innerSize,
	int outerSize)
: _wrapped(std::move(wrapped))
, _innerSize(innerSize)
, _outerSize(outerSize) {
}

int ScaledBotVerifiedEmoji::width() {
	return _outerSize;
}

QString ScaledBotVerifiedEmoji::entityData() {
	return _wrapped->entityData();
}

void ScaledBotVerifiedEmoji::paint(QPainter &p, const Context &context) {
	if (_frame.isNull() || _frameColor != context.textColor) {
		if (!_wrapped->ready()) {
			return;
		}
		const auto ratio = style::DevicePixelRatio();
		const auto sourcePx = Data::FrameSizeFromTag(
			Data::CustomEmojiSizeTag::Isolated);
		_frame = QImage(
			QSize(sourcePx, sourcePx),
			QImage::Format_ARGB32_Premultiplied);
		_frame.setDevicePixelRatio(ratio);
		_frame.fill(Qt::transparent);

		auto painter = QPainter(&_frame);
		painter.translate(-context.position);
		const auto was = context.internal.forceFirstFrame;
		context.internal.forceFirstFrame = true;
		_wrapped->paint(painter, context);
		context.internal.forceFirstFrame = was;
		painter.end();

		_frame = _frame.scaled(
			QSize(_innerSize, _innerSize) * ratio,
			Qt::IgnoreAspectRatio,
			Qt::SmoothTransformation);
		_frameColor = context.textColor;
	}
	const auto skip = (_outerSize - _innerSize) / 2;
	p.drawImage(context.position + QPoint(skip, skip), _frame);
}

void ScaledBotVerifiedEmoji::unload() {
	_wrapped->unload();
}

bool ScaledBotVerifiedEmoji::ready() {
	return !_frame.isNull() || _wrapped->ready();
}

bool ScaledBotVerifiedEmoji::readyInDefaultState() {
	return !_frame.isNull() || _wrapped->ready();
}

[[nodiscard]] std::optional<TextBadgeType> ChooseTextBadge(
		const PeerBadge::Descriptor &descriptor) {
	const auto peer = descriptor.peer;
	if (descriptor.scam) {
		if (const auto type = WarningBadgeType(peer, descriptor.spam)) {
			return type;
		}
	}
	if (descriptor.direct && peer->isMonoforum()) {
		return TextBadgeType::Direct;
	}
	return std::nullopt;
}

} // namespace

std::unique_ptr<Text::CustomEmoji> CreateBotVerifiedEmoji(
		DocumentId iconId,
		Text::CustomEmojiFactory factory,
		Fn<void()> repaint) {
	const auto outer = st::emojiSize;
	const auto inner = int(base::SafeRound(outer * kBotVerifiedScale));
	return MakeWrappedEmoji<ScaledBotVerifiedEmoji>(
		factory(Data::SerializeCustomEmojiId(iconId), { .repaint = repaint }),
		inner,
		outer);
}

struct PeerBadge::EmojiStatus {
	EmojiStatusId id;
	std::unique_ptr<Ui::Text::CustomEmoji> emoji;
	QPoint lastPosition;
	QColor lastColor;
	bool painted = false;
};

struct PeerBadge::KomaruAnimation {
	KomaruAnimation() : timer([this] {
		if (repaint) {
			repaint();
		}
	}) {
	}

	Fn<void()> repaint;
	base::Timer timer;
	crl::time started = 0;
};

struct PeerBadge::BotVerifiedData {
	QImage cache;
	std::unique_ptr<Text::CustomEmoji> icon;
};

void UnreadBadge::setText(const QString &text, bool active) {
	_text = text;
	_active = active;
	const auto st = Dialogs::Ui::UnreadBadgeStyle();
	resize(
		std::max(st.font->width(text) + 2 * st.padding, st.size),
		st.size);
	update();
}

int UnreadBadge::textBaseline() const {
	const auto st = Dialogs::Ui::UnreadBadgeStyle();
	return ((st.size - st.font->height) / 2) + st.font->ascent;
}

void UnreadBadge::paintEvent(QPaintEvent *e) {
	if (_text.isEmpty()) {
		return;
	}

	auto p = QPainter(this);

	UnreadBadgeStyle unreadSt;
	unreadSt.muted = !_active;
	auto unreadRight = width();
	auto unreadTop = 0;
	PaintUnreadBadge(
		p,
		_text,
		unreadRight,
		unreadTop,
		unreadSt);
}

std::optional<TextBadgeType> WarningBadgeType(
		not_null<PeerData*> peer,
		bool spam) {
	if (spam) {
		return TextBadgeType::Spam;
	} else if (peer->isScam()) {
		return TextBadgeType::Scam;
	} else if (peer->isFake()) {
		return TextBadgeType::Fake;
	}
	return std::nullopt;
}

QString TextBadgeText(TextBadgeType type) {
	switch (type) {
	case TextBadgeType::Fake: return tr::lng_fake_badge(tr::now);
	case TextBadgeType::Scam: return tr::lng_scam_badge(tr::now);
	case TextBadgeType::Direct: return tr::lng_direct_badge(tr::now);
	case TextBadgeType::Spam: return tr::lng_spam_badge(tr::now);
	}
	Unexpected("Type in TextBadgeText.");
}

QSize TextBadgeSize(TextBadgeType type) {
	const auto phrase = TextBadgeText(type);
	const auto phraseWidth = st::dialogsScamFont->width(phrase);
	const auto width = st::dialogsScamPadding.left()
		+ phraseWidth
		+ st::dialogsScamPadding.right();
	const auto height = st::dialogsScamPadding.top()
		+ st::dialogsScamFont->height
		+ st::dialogsScamPadding.bottom();
	return { width, height };
}

void DrawTextBadge(
		Painter &p,
		QRect rect,
		int outerWidth,
		const style::color &color,
		const QString &phrase,
		int phraseWidth) {
	auto hq = PainterHighQualityEnabler(p);
	auto pen = color->p;
	pen.setWidth(st::lineWidth);
	p.setPen(pen);
	p.setBrush(Qt::NoBrush);
	p.drawRoundedRect(rect, st::dialogsScamRadius, st::dialogsScamRadius);
	p.setFont(st::dialogsScamFont);
	if (style::DevicePixelRatio() > 1) {
		p.drawText(
			QRect(
				rect.x() + st::dialogsScamPadding.left(),
				rect.y() + st::dialogsScamPadding.top(),
				rect.width() - rect::m::sum::h(st::dialogsScamPadding),
				rect.height() - rect::m::sum::v(st::dialogsScamPadding)),
			Qt::AlignCenter,
			phrase);
	} else {
		p.drawTextLeft(
			rect.x() + st::dialogsScamPadding.left(),
			rect.y() + st::dialogsScamPadding.top(),
			outerWidth,
			phrase,
			phraseWidth);
	}
}

void DrawTextBadge(
		TextBadgeType type,
		Painter &p,
		QRect rect,
		int outerWidth,
		const style::color &color) {
	const auto phrase = TextBadgeText(type);
	DrawTextBadge(
		p,
		rect,
		outerWidth,
		color,
		phrase,
		st::dialogsScamFont->width(phrase));
}

PeerBadge::PeerBadge() = default;

PeerBadge::~PeerBadge() = default;

int PeerBadge::drawGetWidth(Painter &p, Descriptor &&descriptor) {
	Expects(descriptor.customEmojiRepaint != nullptr);

	const auto &settings = AyuSettings::getInstance();
	const auto hidePremiumStatuses = settings.hidePremiumStatuses();

	const auto peer = descriptor.peer;
	if (_emojiStatus) {
		_emojiStatus->painted = false;
	}
	if (const auto type = ChooseTextBadge(descriptor)) {
		_komaruStatuses.clear();
		return drawTextBadge(p, descriptor, *type);
	}
	const auto verifyCheck = descriptor.verified && peer->isVerified();
	const auto premiumMark = descriptor.premium
		&& peer->session().premiumBadgesShown();
	const auto emojiStatus = premiumMark
		&& peer->emojiStatusId()
		&& (peer->isPremium() || peer->isChannel())
		&& !peer->hideEmojiStatus();
	const auto premiumStar = premiumMark
		&& !emojiStatus
		&& peer->isPremium();

	const auto paintVerify = verifyCheck
		&& (descriptor.prioritizeVerification
			|| descriptor.bothVerifyAndStatus
			|| !emojiStatus);
	const auto paintEmoji = emojiStatus
		&& (!paintVerify || descriptor.bothVerifyAndStatus)
		&& !hidePremiumStatuses;
	const auto paintStar = premiumStar && !paintVerify
		&& !hidePremiumStatuses;

	// KomaruGram: the exteraGram / AyuGram developer and supporter arrows can
	// be hidden on their own, apart from premium statuses.
	const auto hideExteraBadges = settings.hideExteraBadges();
	const auto paintExteraCustom =
		isCustomBadgePeer(getBareID(peer))
		&& !hidePremiumStatuses
		&& !hideExteraBadges;
	const auto paintExteraDev = isExteraPeer(getBareID(peer))
		&& !paintExteraCustom
		&& !hidePremiumStatuses
		&& !hideExteraBadges;
	const auto paintExteraSupporter = !paintExteraDev
		&& isSupporterPeer(getBareID(peer))
		&& !paintExteraCustom
		&& !hidePremiumStatuses
		&& !hideExteraBadges;
	const auto paintExtera = paintExteraDev || paintExteraSupporter;
	auto exteraWidth = 0;
	if (paintExteraDev) {
		exteraWidth = descriptor.exteraOfficial->width();
	} else if (paintExteraSupporter) {
		exteraWidth = descriptor.exteraSupporter->width();
	}

	// KomaruGram faces sit between the name and the arrow: the developer
	// face first, then the supporter one. They hide with the arrows.
	const auto komaruDeveloper = hideExteraBadges
		? nullptr
		: KomaruBadges::Developer(getBareID(peer));
	const auto komaruSupporter = hideExteraBadges
		? nullptr
		: KomaruBadges::Supporter(getBareID(peer));
	auto komaruStatuses = hideExteraBadges
		? std::vector<uint64>()
		: KomaruBadges::Statuses(getBareID(peer));
	const auto customEmojiWidth = CustomStatusWidth();
	const auto exteraCustomWidth = paintExteraCustom ? customEmojiWidth : 0;
	const auto komaruSize = descriptor.exteraSupporter->width()
		+ st::dialogsPeerStatusSkip;
	const auto facesWidth = (komaruDeveloper ? komaruSize : 0)
		+ (komaruSupporter ? komaruSize : 0);
	const auto verifyWidth = paintVerify ? descriptor.verified->width() : 0;
	const auto verifyAfterEmojiWidth = (paintVerify && !paintExtera)
		? verifyWidth
		: 0;
	const auto premiumWidth = paintEmoji
		? customEmojiWidth
		: paintStar
		? descriptor.premium->width()
		: 0;
	const auto reserved = facesWidth
		+ exteraWidth
		+ exteraCustomWidth
		+ verifyAfterEmojiWidth
		+ premiumWidth;
	const auto available = descriptor.rectForName.width() - reserved;
	const auto minNameWidth = std::min(
		descriptor.nameWidth,
		descriptor.rectForName.height());
	const auto fit = std::max((available - minNameWidth) / customEmojiWidth, 0);
	if (int(komaruStatuses.size()) > fit) {
		komaruStatuses.resize(fit);
	}
	_komaruStatuses.resize(komaruStatuses.size());
	const auto komaruStatusWidth = customEmojiWidth
		* int(komaruStatuses.size());
	const auto komaruWidth = facesWidth + komaruStatusWidth;
	const auto paintKomaru = (komaruWidth > 0);
	const auto paintTail = paintExtera || paintExteraCustom || paintKomaru;
	const auto tailWidth = exteraWidth + exteraCustomWidth + komaruWidth;

	auto result = 0;
	if (paintEmoji) {
		auto &rectForName = descriptor.rectForName;
		if (verifyAfterEmojiWidth) {
			rectForName.setWidth(rectForName.width() - verifyAfterEmojiWidth);
		}
		if (paintTail) {
			rectForName.setWidth(rectForName.width() - tailWidth);
		}
		result += drawPremiumEmojiStatus(p, descriptor);
		if (!paintVerify && !paintTail) {
			return result;
		}
		if (verifyAfterEmojiWidth) {
			rectForName.setWidth(rectForName.width() + verifyAfterEmojiWidth);
		}
		if (paintTail) {
			rectForName.setWidth(rectForName.width() + tailWidth);
		}
		descriptor.nameWidth += result;
	}

	if (paintTail) {
		// Draws one badge while keeping room for the ones after it.
		auto &rectForName = descriptor.rectForName;
		const auto drawKeeping = [&](int after, auto &&draw) {
			rectForName.setWidth(rectForName.width() - after);
			const auto width = draw();
			rectForName.setWidth(rectForName.width() + after);
			result += width;
			descriptor.nameWidth += width;
		};
		// The arrow takes the place of the verified check, as before.
		const auto afterKomaru = exteraWidth
			+ exteraCustomWidth
			+ ((paintVerify && !paintExtera) ? verifyWidth : 0);
		const auto afterFaces = komaruStatusWidth + afterKomaru;
		if (paintStar) {
			drawKeeping(komaruWidth + afterKomaru, [&] {
				return drawPremiumStar(p, descriptor);
			});
		}
		if (komaruDeveloper) {
			const auto supporter = komaruSupporter ? komaruSize : 0;
			drawKeeping(supporter + afterFaces, [&] {
				return drawKomaru(p, descriptor, *komaruDeveloper);
			});
		}
		if (komaruSupporter) {
			drawKeeping(afterFaces, [&] {
				return drawKomaru(p, descriptor, *komaruSupporter);
			});
		}
		for (auto i = 0; i != int(komaruStatuses.size()); ++i) {
			const auto later = int(komaruStatuses.size()) - i - 1;
			drawKeeping(later * customEmojiWidth + afterKomaru, [&] {
				return drawCustomStatus(
					p,
					descriptor,
					EmojiStatusId{ .documentId = komaruStatuses[i] },
					_komaruStatuses[i]);
			});
		}
		if (paintExteraCustom) {
			drawKeeping(paintVerify ? verifyWidth : 0, [&] {
				return drawExteraCustom(p, descriptor);
			});
			if (paintVerify) {
				result += drawVerifyCheck(p, descriptor);
			}
		} else if (paintExteraDev) {
			result += drawExteraOfficial(p, descriptor);
		} else if (paintExteraSupporter) {
			result += drawExteraSupporter(p, descriptor);
		} else if (paintVerify) {
			result += drawVerifyCheck(p, descriptor);
		}
		return result;
	}

	if (paintVerify) {
		result += drawVerifyCheck(p, descriptor);
		return result;
	} else if (paintStar) {
		return drawPremiumStar(p, descriptor);
	}
	return 0;
}

int PeerBadge::drawTextBadge(
		Painter &p,
		const Descriptor &descriptor,
		TextBadgeType type) {
	const auto phrase = TextBadgeText(type);
	const auto phraseWidth = st::dialogsScamFont->width(phrase);
	const auto width = st::dialogsScamPadding.left()
		+ phraseWidth
		+ st::dialogsScamPadding.right();
	const auto height = st::dialogsScamPadding.top()
		+ st::dialogsScamFont->height
		+ st::dialogsScamPadding.bottom();
	const auto rectForName = descriptor.rectForName;
	const auto rect = QRect(
		(rectForName.x()
			+ std::min(
				descriptor.nameWidth + st::dialogsScamSkip,
				rectForName.width() - width)),
		rectForName.y() + (rectForName.height() - height) / 2,
		width,
		height);
	DrawTextBadge(
		p,
		rect,
		descriptor.outerWidth,
		*((type == TextBadgeType::Direct)
			? descriptor.direct
			: descriptor.scam),
		phrase,
		phraseWidth);
	return st::dialogsScamSkip + width;
}

int PeerBadge::drawVerifyCheck(Painter &p, const Descriptor &descriptor) {
	const auto iconw = descriptor.verified->width();
	const auto rectForName = descriptor.rectForName;
	const auto nameWidth = descriptor.nameWidth;
	descriptor.verified->paint(
		p,
		rectForName.x() + std::min(nameWidth, rectForName.width() - iconw),
		rectForName.y(),
		descriptor.outerWidth);
	return iconw;
}

int PeerBadge::drawPremiumEmojiStatus(
		Painter &p,
		const Descriptor &descriptor) {
	const auto peer = descriptor.peer;
	const auto id = peer->emojiStatusId();
	if (!_emojiStatus) {
		_emojiStatus = std::make_unique<EmojiStatus>();
	}
	if (_emojiStatus->id != id) {
		using namespace Ui::Text;
		auto &manager = peer->session().data().customEmojiManager();
		_emojiStatus->id = id;
		_emojiStatus->emoji = MakeWrappedEmoji<LimitedLoopsEmoji>(
			manager.create(
				Data::EmojiStatusCustomId(id),
				descriptor.customEmojiRepaint),
			kPlayStatusLimit);
	}
	if (!_emojiStatus->emoji) {
		return 0;
	}
	_emojiStatus->lastPosition = CustomStatusRect(descriptor).topLeft();
	_emojiStatus->lastColor = (*descriptor.premiumFg)->c;
	_emojiStatus->painted = true;
	_emojiStatus->emoji->paint(p, {
		.textColor = _emojiStatus->lastColor,
		.now = descriptor.now,
		.position = _emojiStatus->lastPosition,
		.paused = descriptor.paused || On(PowerSaving::kEmojiStatus),
	});
	return CustomStatusWidth();
}

int PeerBadge::drawExteraCustom(
		Painter &p,
		const Descriptor &descriptor) {
	return drawCustomStatus(
		p,
		descriptor,
		getCustomBadge(getBareID(descriptor.peer)).emojiStatusId,
		_exteraCustomStatus);
}

int PeerBadge::drawCustomStatus(
		Painter &p,
		const Descriptor &descriptor,
		EmojiStatusId id,
		std::unique_ptr<EmojiStatus> &slot) {
	const auto peer = descriptor.peer;
	if (!slot) {
		slot = std::make_unique<EmojiStatus>();
	}
	if (slot->id != id) {
		using namespace Ui::Text;
		auto &manager = peer->session().data().customEmojiManager();
		slot->id = id;
		slot->emoji = std::make_unique<LimitedLoopsEmoji>(
			manager.create(
				Data::EmojiStatusCustomId(id),
				descriptor.customEmojiRepaint),
			kPlayStatusLimit);
	}
	if (!slot->emoji) {
		return 0;
	}
	slot->emoji->paint(p, {
		.textColor = (*descriptor.premiumFg)->c,
		.now = descriptor.now,
		.position = CustomStatusRect(descriptor).topLeft(),
		.paused = descriptor.paused || On(PowerSaving::kEmojiStatus),
	});
	return CustomStatusWidth();
}

int PeerBadge::drawPremiumStar(Painter &p, const Descriptor &descriptor) {
	const auto rectForName = descriptor.rectForName;
	const auto iconw = descriptor.premium->width();
	const auto iconx = rectForName.x()
		+ std::min(descriptor.nameWidth, rectForName.width() - iconw);
	const auto icony = rectForName.y();
	_emojiStatus = nullptr;
	descriptor.premium->paint(p, iconx, icony, descriptor.outerWidth);
	return iconw;
}

int PeerBadge::drawExteraOfficial(Painter &p, const Descriptor &descriptor) {
	const auto iconw = descriptor.exteraOfficial->width();
	const auto rectForName = descriptor.rectForName;
	const auto nameWidth = descriptor.nameWidth;
	const auto top = rectForName.y()
		+ (rectForName.height() - descriptor.exteraOfficial->height()) / 2;
	descriptor.exteraOfficial->paint(
		p,
		rectForName.x() + qMin(nameWidth, rectForName.width() - iconw),
		top,
		descriptor.outerWidth);
	return iconw;
}

int PeerBadge::drawExteraSupporter(Painter &p, const Descriptor &descriptor) {
	const auto iconw = descriptor.exteraSupporter->width();
	const auto rectForName = descriptor.rectForName;
	const auto nameWidth = descriptor.nameWidth;
	const auto top = rectForName.y()
		+ (rectForName.height() - descriptor.exteraSupporter->height()) / 2;
	descriptor.exteraSupporter->paint(
		p,
		rectForName.x() + qMin(nameWidth, rectForName.width() - iconw),
		top,
		descriptor.outerWidth);
	return iconw;
}

int PeerBadge::drawKomaru(
		Painter &p,
		const Descriptor &descriptor,
		const KomaruBadges::Entry &entry) {
	const auto icon = descriptor.exteraSupporter;
	const auto iconw = icon->width();
	const auto skip = st::dialogsPeerStatusSkip;
	const auto width = skip + iconw;
	const auto rectForName = descriptor.rectForName;
	const auto left = rectForName.x() + skip
		+ std::min(descriptor.nameWidth, rectForName.width() - width);
	const auto top = rectForName.y()
		+ (rectForName.height() - icon->height()) / 2;
	const auto now = descriptor.now ? descriptor.now : crl::now();
	const auto animated = !descriptor.paused && KomaruBadges::Animated();
	if (animated && !_komaruAnimation) {
		_komaruAnimation = std::make_unique<KomaruAnimation>();
		_komaruAnimation->started = now;
	}
	// Like emoji statuses, a face plays for a while and then stays still.
	const auto playedTill = _komaruAnimation
		? (_komaruAnimation->started + kKomaruPlayDuration)
		: now;
	const auto playing = animated && (now < playedTill);
	KomaruBadges::Paint(
		p,
		style::rtlrect(left, top, iconw, icon->height(), descriptor.outerWidth),
		entry,
		animated ? std::min(now, playedTill) : 0,
		(*descriptor.premiumFg)->c);
	if (playing) {
		_komaruAnimation->repaint = descriptor.customEmojiRepaint;
		if (!_komaruAnimation->timer.isActive()) {
			_komaruAnimation->timer.callOnce(KomaruBadges::kFrameDelay);
		}
	}
	return width;
}

QRect PeerBadge::emojiStatusRect() const {
	if (!_emojiStatus || !_emojiStatus->emoji || !_emojiStatus->painted) {
		return QRect();
	}
	return QRect(
		_emojiStatus->lastPosition,
		Size(CustomStatusSize()));
}

void PeerBadge::paintEmojiStatusFrame(
		QPainter &p,
		crl::time now,
		bool paused) {
	if (!_emojiStatus || !_emojiStatus->emoji || !_emojiStatus->painted) {
		return;
	}
	paintEmojiStatusFrame(p, now, paused, _emojiStatus->lastPosition);
}

void PeerBadge::paintEmojiStatusFrame(
		QPainter &p,
		crl::time now,
		bool paused,
		QPoint position) {
	if (!_emojiStatus || !_emojiStatus->emoji || !_emojiStatus->painted) {
		return;
	}
	_emojiStatus->emoji->paint(p, {
		.textColor = _emojiStatus->lastColor,
		.now = now,
		.position = position,
		.paused = paused || On(PowerSaving::kEmojiStatus),
	});
}

void PeerBadge::unload() {
	_emojiStatus = nullptr;
	_exteraCustomStatus = nullptr;
	_komaruStatuses.clear();
	_komaruAnimation = nullptr;
}

bool PeerBadge::ready(const BotVerifyDetails *details) const {
	if (!details || !*details) {
		_botVerifiedData = nullptr;
		return true;
	} else if (!_botVerifiedData) {
		return false;
	}
	if (!details->iconId) {
		_botVerifiedData->icon = nullptr;
	} else if (!_botVerifiedData->icon
		|| (_botVerifiedData->icon->entityData()
			!= Data::SerializeCustomEmojiId(details->iconId))) {
		return false;
	}
	return true;
}

void PeerBadge::set(
		not_null<const BotVerifyDetails*> details,
		Ui::Text::CustomEmojiFactory factory,
		Fn<void()> repaint) {
	if (!_botVerifiedData) {
		_botVerifiedData = std::make_unique<BotVerifiedData>();
	}
	if (details->iconId) {
		_botVerifiedData->icon = CreateBotVerifiedEmoji(
			details->iconId,
			std::move(factory),
			std::move(repaint));
	}
}

int PeerBadge::drawVerified(
		QPainter &p,
		QPoint position,
		const style::VerifiedBadge &st) {
	const auto data = _botVerifiedData.get();
	if (!data) {
		return 0;
	}
	if (const auto icon = data->icon.get()) {
		icon->paint(p, {
			.textColor = st.color->c,
			.now = crl::now(),
			.position = position + st.position,
		});
		return icon->width();
	}
	return 0;
}

} // namespace Ui
