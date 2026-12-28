// This is the source code of AyuGram for Desktop.
//
// We do not and cannot prevent the use of our code,
// but be respectful and credit the original author.
//
// Copyright @Radolyn, 2026
#pragma once

#include "ui/widgets/buttons.h"

namespace Ui {
class FlatLabel;
} // namespace Ui

namespace Data {
class DocumentMedia;
}

namespace Info::Profile {

struct MusicButtonData;

struct ResultCover
{
	QPixmap pix;
	QColor bg;
	QColor accent;
	bool noCover;
};

class AyuMusicButton final : public Ui::RippleButton
{
public:
	AyuMusicButton(QWidget *parent, MusicButtonData data, std::optional<QColor> overrideBg, Fn<void()> handler);
	~AyuMusicButton();

	void updateData(MusicButtonData data);
	void setCornerRadius(int radius);
	void setPadding(QMargins padding);
	void setPlayIconShown(bool shown);
	// Theme colors whatever the adaptive cover color setting says.
	void setThemeColors(bool theme);
	void setNowPlayingCard(bool enabled);
	void setProfileColors(
		std::optional<QColor> bg,
		std::optional<QColor> bgEnd,
		std::optional<QColor> accent);
	void setMeta(const QString &album, const QString &platform);
	void setExternalCover(QImage image);
	void setPlayClickedCallback(Fn<void()> callback);

	rpl::producer<> onReady() const {
		return _onReady.events();
	}

private:
	void downloadAndMakeCover(FullMsgId msgId);
	void makeCover();

	void paintEvent(QPaintEvent *e) override;
	void mousePressEvent(QMouseEvent *e) override;
	int resizeGetHeight(int newWidth) override;
	[[nodiscard]] QRectF playButtonRect() const;

	std::unique_ptr<Ui::FlatLabel> _performer;
	std::unique_ptr<Ui::FlatLabel> _title;
	std::unique_ptr<Ui::FlatLabel> _meta;
	std::shared_ptr<Data::DocumentMedia> _mediaView;
	std::optional<ResultCover> _currentCover;
	rpl::event_stream<> _onReady;

	QString _performerText;
	QString _titleText;
	QString _metaText;

	std::optional<QColor> _overrideBg;
	std::optional<QColor> _profileBg;
	std::optional<QColor> _profileBgEnd;
	std::optional<QColor> _profileAccent;
	std::optional<QImage> _externalCover;
	int _radius = 0;
	std::optional<QMargins> _padding;
	bool _playIcon = false;
	bool _themeColors = false;
	bool _nowPlayingCard = false;
	Fn<void()> _playHandler;
	QPoint _lastPressPos;
	uint64 _coverGeneration = 0;
	rpl::lifetime _thumbnailLifetime;

};

} // namespace Info::Profile
