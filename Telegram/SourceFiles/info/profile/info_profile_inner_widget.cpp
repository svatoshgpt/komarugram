/*
This file is part of Telegram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "info/profile/info_profile_inner_widget.h"

#include "api/api_peer_photo.h"
#include "apiwrap.h"
#include "data/data_changes.h"
#include "data/data_channel.h"
#include "data/data_file_origin.h"
#include "data/data_forum_topic.h"
#include "data/data_peer.h"
#include "data/data_photo.h"
#include "data/data_saved_sublist.h"
#include "data/data_user.h"
#include "info/profile/tabs/adapters/info_profile_tab_chats.h"
#include "info/profile/tabs/adapters/info_profile_tab_media.h"
#include "info/profile/tabs/adapters/info_profile_tab_members.h"
#include "info/profile/tabs/adapters/info_profile_tab_peer_lists.h"
#include "info/profile/tabs/adapters/info_profile_tab_polls.h"
#include "info/profile/tabs/adapters/info_profile_tab_saved.h"
#include "info/profile/tabs/adapters/info_profile_tab_stories.h"
#include "info/profile/tabs/info_profile_tabs_host.h"
#include "info/profile/info_profile_actions.h"
#include "info/profile/info_profile_bot_media_previews.h"
#include "info/profile/info_profile_icon.h"
#include "info/profile/info_profile_members.h"
#include "info/profile/info_profile_shared_media_classic.h"
#include "info/profile/info_profile_top_bar.h"
#include "info/profile/info_profile_values.h"
#include "info/profile/info_profile_widget.h"
#include "info/saved/info_saved_music_widget.h"
#include "data/data_changes.h"
#include "data/data_channel.h"
#include "data/data_forum_topic.h"
#include "data/data_peer.h"
#include "data/data_photo.h"
#include "data/data_file_origin.h"
#include "data/data_user.h"
#include "data/data_saved_sublist.h"
#include "data/data_saved_music.h"
#include "data/data_session.h"
#include "data/data_document.h"
#include "history/history_item.h"
#include "data/data_media_types.h"
#include "api/api_peer_colors.h"
#include "apiwrap.h"
#include "data/data_emoji_statuses.h"
#include "api/api_peer_photo.h"
#include "info/info_controller.h"
#include "info/info_memento.h"
#include "info/info_wrap_widget.h"
#include "info_profile_actions.h"
#include "lang/lang_keys.h"
#include "main/main_session.h"
#include "ui/text/custom_emoji_helper.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/checkbox.h"
#include "ui/widgets/labels.h"
#include "ui/widgets/scroll_area.h"
#include "ui/widgets/shadow.h"
#include "ui/wrap/fade_wrap.h"
#include "ui/wrap/slide_wrap.h"
#include "ui/wrap/vertical_layout.h"
#include "ui/new_badges.h"
#include "ui/painter.h"
#include "ui/ui_utility.h"
#include "ui/vertical_list.h"

#include "styles/style_info.h"

// AyuGram includes
#include "ayu/ayu_settings.h"
#include "ayu/features/komaru/extera_now_playing.h"
#include "ayu/features/komaru/now_playing.h"
#include "ayu/ui/components/saved_music.h"
#include "info/profile/info_profile_music_button.h"
#include "media/audio/media_audio.h"
#include "media/player/media_player_instance.h"
#include "styles/style_ayu_styles.h"
#include "styles/style_layers.h"
#include "ui/basic_click_handlers.h"
#include "ui/chat/chat_style.h"


namespace Info {
namespace Profile {

namespace {

constexpr auto kMembersInlineMax = 5;

using NowPlayingTrack = std::optional<KomaruNowPlaying::Track>;

// Another KomaruGram user's track, from the "🎧 Artist — Title | bio" they publish.
[[nodiscard]] NowPlayingTrack TrackFromBio(const QString &about) {
	const auto prefix = u"🎧 "_q;
	if (!about.startsWith(prefix)) {
		return std::nullopt;
	}
	const auto song = about.mid(prefix.size()).section(u" | "_q, 0, 0);
	const auto dash = song.indexOf(u" — "_q);
	if (dash <= 0) {
		return std::nullopt;
	}
	auto result = KomaruNowPlaying::Track{
		.title = song.mid(dash + 3).trimmed(),
		.artist = song.left(dash).trimmed(),
	};
	if (result.title.isEmpty() || result.title.endsWith(QChar(0x2026))) {
		return std::nullopt;
	}
	result.url = u"https://open.spotify.com/search/"_q
		+ QString::fromUtf8(QUrl::toPercentEncoding(
			result.artist + ' ' + result.title));
	return result;
}

[[nodiscard]] QString SearchUrl(const QString &artist, const QString &title) {
	return u"https://open.spotify.com/search/"_q
		+ QString::fromUtf8(QUrl::toPercentEncoding(artist + ' ' + title));
}

// The first track pinned to the profile, the one Telegram shows on top.
[[nodiscard]] rpl::producer<NowPlayingTrack> ProfileMusicTrackValue(
		not_null<UserData*> user) {
	const auto savedMusic = &user->owner().savedMusic();
	const auto peerId = user->id;
	if (savedMusic->list(peerId).empty() && !savedMusic->fullyLoaded(peerId)) {
		savedMusic->loadMore(peerId);
	}
	if (user->isSelf()) {
		user->updateFull();
	}
	return rpl::single(
		peerId
	) | rpl::then(
		savedMusic->changed() | rpl::filter(rpl::mappers::_1 == peerId)
	) | rpl::map([=]() -> NowPlayingTrack {
		const auto &list = savedMusic->list(peerId);
		const auto media = list.empty() ? nullptr : list.front()->media();
		const auto document = media ? media->document() : nullptr;
		if (!document) {
			return std::nullopt;
		}
		const auto song = document->song();
		auto title = song ? song->title.trimmed() : QString();
		auto artist = song ? song->performer.trimmed() : QString();
		if (title.isEmpty()) {
			title = document->filename().trimmed();
			if (const auto dot = title.lastIndexOf('.'); dot > 0) {
				title = title.left(dot);
			}
		}
		if (title.isEmpty()) {
			return std::nullopt;
		}
		return KomaruNowPlaying::Track{
			.title = title,
			.artist = artist,
			.platform = u"TELEGRAM"_q,
			.url = SearchUrl(artist, title),
		};
	});
}

// What exteraGram knows the user plays, else the bio, else the profile music.
[[nodiscard]] rpl::producer<NowPlayingTrack> OtherTrackValue(
		not_null<UserData*> user) {
	return rpl::combine(
		KomaruExteraNowPlaying::Value(
			uint64(user->id.value & PeerId::kChatTypeMask)),
		AboutValue(user),
		ProfileMusicTrackValue(user)
	) | rpl::map([](
			const KomaruExteraNowPlaying::Track &extera,
			const TextWithEntities &about,
			const NowPlayingTrack &music) -> NowPlayingTrack {
		if (!extera.empty()) {
			return KomaruNowPlaying::Track{
				.title = extera.title,
				.artist = extera.artist,
				.album = extera.album,
				.platform = extera.platform,
				.url = extera.url,
				.cover = extera.cover,
			};
		} else if (auto bio = TrackFromBio(about.text)) {
			return bio;
		}
		return music;
	});
}

// Local desktop Now Playing, else exteraGram API, else bio, else pinned profile music.
[[nodiscard]] rpl::producer<NowPlayingTrack> SelfTrackValue(
		not_null<UserData*> user) {
	return rpl::combine(
		KomaruNowPlaying::Value(),
		OtherTrackValue(user)
	) | rpl::map([](
			const NowPlayingTrack &playing,
			const NowPlayingTrack &fallback) {
		return playing ? playing : fallback;
	});
}

// Official cover art from exteraGram/service URL, falling back to iTunes Search.
[[nodiscard]] rpl::producer<QImage> OfficialCoverValue(
		rpl::producer<NowPlayingTrack> tracks) {
	return std::move(
		tracks
	) | rpl::map([](const NowPlayingTrack &track) {
		return track
			? KomaruExteraNowPlaying::CoverValue(
				track->title,
				track->artist,
				track->cover)
			: rpl::single(QImage());
	}) | rpl::flatten_latest();
}

[[nodiscard]] Ui::VerticalBlocks::Part NowPlayingSection(
		not_null<Ui::RpWidget*> parent,
		not_null<Controller*> controller,
		not_null<UserData*> user,
		rpl::producer<NowPlayingTrack> tracks,
		rpl::producer<QImage> covers) {
	// The stack only places separators by `shown`; a block hides itself.
	auto wrap = object_ptr<Ui::SlideWrap<Ui::VerticalLayout>>(
		parent,
		object_ptr<Ui::VerticalLayout>(parent));
	const auto result = wrap->entity();
	const auto track = wrap->lifetime().make_state<
		rpl::variable<NowPlayingTrack>>(std::move(tracks));
	const auto url = std::make_shared<QString>();
	const auto button = result->add(
		object_ptr<AyuMusicButton>(
			result,
			MusicButtonData{
				.name = Ui::Text::FormatSongName(QString(), QString(), QString()),
			},
			std::nullopt,
			[=] {
				const auto current = track->current();
				const auto isExternalApi = current
					&& !current->platform.isEmpty()
					&& (current->platform.toUpper() != u"TELEGRAM"_q)
					&& !url->isEmpty();
				if (isExternalApi) {
					UrlClickHandler::Open(*url);
					return;
				}
				const auto &list = user->owner().savedMusic().list(user->id);
				if (!list.empty()
					|| (current && current->platform == u"TELEGRAM"_q)) {
					controller->showSection(Info::Saved::MakeMusic(user));
					return;
				}
				if (!url->isEmpty()) {
					UrlClickHandler::Open(*url);
				}
			}),
		QMargins(
			st::boxRowPadding.left(),
			st::infoProfileSkip / 2,
			st::boxRowPadding.right(),
			st::infoProfileSkip));
	button->setCornerRadius(st::roundRadiusLarge);
	button->setPadding(st::ayuNowPlayingPadding);
	button->setThemeColors(true);
	button->setNowPlayingCard(true);
	button->setPlayIconShown(true);
	button->setPlayClickedCallback([=] {
		const auto current = track->current();
		const auto &list = user->owner().savedMusic().list(user->id);
		HistoryItem *matched = nullptr;
		if (current && !list.empty()) {
			const auto wantedTitle = current->title.trimmed().toLower();
			for (const auto &item : list) {
				const auto media = item->media();
				const auto doc = media ? media->document() : nullptr;
				const auto song = doc ? doc->song() : nullptr;
				if (song && song->title.trimmed().toLower() == wantedTitle) {
					matched = item;
					break;
				}
			}
			if (!matched && current->platform == u"TELEGRAM"_q) {
				matched = list.front();
			}
		}
		if (matched) {
			if (const auto media = matched->media()) {
				if (const auto doc = media->document()) {
					::Media::Player::instance()->play({
						doc,
						matched->fullId(),
					});
					return;
				}
			}
		}
		if (!url->isEmpty()) {
			UrlClickHandler::Open(*url);
		}
	});
	const auto sectionBg = result->lifetime().make_state<std::optional<QColor>>();
	result->paintRequest() | rpl::on_next([=](QRect clip) {
		const auto bg = (*sectionBg && (*sectionBg)->isValid())
			? **sectionBg
			: st::boxDividerBg->c;
		QPainter(result).fillRect(clip, bg);
	}, result->lifetime());
	const auto applyProfileColors = [=] {
		if (const auto nft = user->emojiStatusId().collectible;
			nft && nft->edgeColor.isValid()) {
			*sectionBg = nft->edgeColor;
			const auto center = nft->centerColor.isValid()
				? nft->centerColor
				: nft->edgeColor;
			const auto accent = nft->textColor.isValid()
				? nft->textColor
				: center;
			button->setProfileColors(nft->edgeColor, center, accent);
			result->update();
			return;
		}
		if (const auto profile = user->session().api().peerColors().colorProfileFor(user);
			profile && !profile->bg.empty()) {
			const auto edge = profile->bg.front();
			const auto center = (profile->bg.size() > 1)
				? profile->bg[1]
				: edge;
			*sectionBg = edge;
			const auto accent = !profile->palette.empty()
				? profile->palette.front()
				: center;
			button->setProfileColors(edge, center, accent);
			result->update();
			return;
		}
		*sectionBg = std::nullopt;
		button->setProfileColors(std::nullopt, std::nullopt, std::nullopt);
		result->update();
	};
	applyProfileColors();
	rpl::merge(
		style::PaletteChanged(),
		user->session().changes().peerUpdates(
			user,
			Data::PeerUpdate::Flag::Color
				| Data::PeerUpdate::Flag::EmojiStatus
				| Data::PeerUpdate::Flag::FullInfo
		) | rpl::to_empty
	) | rpl::on_next([=] {
		applyProfileColors();
	}, button->lifetime());
	const auto savedMusicChanged = rpl::single(
		rpl::empty
	) | rpl::then(
		user->owner().savedMusic().changed(
		) | rpl::filter([=](PeerId id) {
			return id == user->id;
		}) | rpl::to_empty
	);
	rpl::combine(
		track->value(),
		std::move(covers),
		std::move(savedMusicChanged)
	) | rpl::filter([](
			const NowPlayingTrack &track,
			const QImage &,
			rpl::empty_value) {
		return track.has_value();
	}) | rpl::on_next([=](
			const NowPlayingTrack &track,
			QImage cover,
			rpl::empty_value) {
		*url = track->url;
		std::shared_ptr<Data::DocumentMedia> mediaView;
		FullMsgId msgId;
		if (track->platform == u"TELEGRAM"_q) {
			const auto &list = user->owner().savedMusic().list(user->id);
			if (list.empty()) {
				user->owner().savedMusic().loadMore(user->id);
			} else {
				const auto wantedTitle = track->title.trimmed().toLower();
				HistoryItem *matched = nullptr;
				for (const auto &item : list) {
					const auto media = item->media();
					const auto doc = media ? media->document() : nullptr;
					const auto song = doc ? doc->song() : nullptr;
					if (song && song->title.trimmed().toLower() == wantedTitle) {
						matched = item;
						break;
					}
				}
				const auto item = matched ? not_null(matched) : list.front();
				if (const auto media = item->media()) {
					if (const auto doc = media->document()) {
						mediaView = doc->createMediaView();
						msgId = item->fullId();
					}
				}
			}
		}
		button->setExternalCover(std::move(cover));
		button->updateData({
			.name = Ui::Text::FormatSongName(
				QString(),
				track->title,
				track->artist),
			.title = track->title,
			.performer = track->artist,
			.msgId = msgId,
			.mediaView = std::move(mediaView),
		});
		button->setMeta(track->album, track->platform);
	}, button->lifetime());
	const auto shown = [=] {
		return track->value() | rpl::map([](const NowPlayingTrack &track) {
			return track.has_value();
		});
	};
	wrap->setDuration(st::infoSlideDuration)->toggleOn(shown());
	wrap->finishAnimating();
	return {
		.widget = std::move(wrap),
		.shown = shown(),
	};
}

[[nodiscard]] rpl::producer<bool> MembersInTabValue(not_null<PeerData*> peer) {
	const auto channel = peer->asChannel();
	return MembersCountValue(
		peer
	) | rpl::filter([=](int count) {
		return (count > 0) && (!channel || channel->membersCountKnown());
	}) | rpl::map([](int count) {
		return (count > kMembersInlineMax);
	}) | rpl::take(1);
}

} // namespace

void AddUnofficialSecurityRiskWarning(
		not_null<Ui::VerticalLayout*> layout,
		not_null<UserData*> user) {
	const auto wrap = layout->add(
		object_ptr<Ui::SlideWrap<Ui::VerticalLayout>>(
			layout,
			object_ptr<Ui::VerticalLayout>(layout)));
	const auto content = wrap->entity();
	user->session().changes().peerFlagsValue(
		user,
		Data::PeerUpdate::Flag::FullInfo
	) | rpl::on_next([=] {
		while (content->count()) {
			delete content->widgetAt(0);
		}
		const auto risk = user->unofficialSecurityRisk();
		if (risk) {
			auto helper = Ui::Text::CustomEmojiHelper();
			auto icon = helper.paletteDependent(Ui::AttentionMarkEmoji());
			auto label = object_ptr<Ui::FlatLabel>(
				content,
				tr::lng_profile_unofficial_warning(
					lt_icon,
					rpl::single(std::move(icon)),
					lt_name,
					rpl::single(TextWithEntities{ user->firstName }),
					tr::marked),
				st::defaultDividerLabel.label,
				st::defaultPopupMenu,
				helper.context([=] { content->update(); }));
			content->add(object_ptr<Ui::DividerLabel>(
				content,
				std::move(label),
				st::defaultBoxDividerLabelPadding,
				st::defaultDividerLabel.bar,
				RectParts()));
		}
		content->resizeToWidth(content->width());
		wrap->toggle(risk, anim::type::instant);
	}, content->lifetime());
}

void AddNowPlayingBlock(
		not_null<Ui::VerticalLayout*> container,
		Ui::VerticalBlocks &blocks,
		not_null<Controller*> controller,
		not_null<UserData*> user,
		int topSkipHeight) {
	auto tracks = (user->isSelf()
		? SelfTrackValue(user)
		: OtherTrackValue(user)
	) | rpl::start_spawning(container->lifetime());
	auto covers = OfficialCoverValue(rpl::duplicate(tracks));
	auto topSkip = container->add(
		object_ptr<Ui::SlideWrap<Ui::FixedHeightWidget>>(
			container,
			object_ptr<Ui::FixedHeightWidget>(container, topSkipHeight)));
	topSkip->toggleOn(
		rpl::duplicate(tracks) | rpl::map([](const NowPlayingTrack &t) {
			return !t.has_value();
		}),
		anim::type::instant);
	blocks.add(NowPlayingSection(
		container,
		controller,
		user,
		std::move(tracks),
		std::move(covers)));
}
InnerWidget::InnerWidget(
	QWidget *parent,
	not_null<Controller*> controller,
	Origin origin)
: RpWidget(parent)
, _controller(controller)
, _peer(_controller->key().peer())
, _migrated(_controller->migrated())
, _topic(_controller->key().topic())
, _sublist(_controller->key().sublist())
, _savedMessages(_controller->key().savedMessages() != nullptr)
, _content(setupContent(this, origin)) {
	_content->heightValue(
	) | rpl::on_next([this](int height) {
		if (!_inResize) {
			resizeToWidth(width());
			updateDesiredHeight();
		}
	}, lifetime());
}

rpl::producer<> InnerWidget::backRequest() const {
	return _backClicks.events();
}

object_ptr<Ui::RpWidget> InnerWidget::setupContent(
		not_null<RpWidget*> parent,
		Origin origin) {
	if (const auto user = _peer->asUser()) {
		user->session().changes().peerFlagsValue(
			user,
			Data::PeerUpdate::Flag::FullInfo
		) | rpl::on_next([=] {
			const auto &photos = user->session().api().peerPhoto();
			if (const auto original = photos.nonPersonalPhoto(user)) {
				// Preload it for the edit contact box.
				_nonPersonalView = original->createMediaView();
				const auto id = peerToUser(user->id);
				original->load(Data::FileOriginFullUser{ id });
			}
		}, lifetime());
	}

	auto result = object_ptr<Ui::VerticalLayout>(parent);

	if (!_savedMessages) {
		if (const auto user = _peer->asUser()) {
			AddUnofficialSecurityRiskWarning(result.data(), user);
		}
	}

	const auto skip = st::infoProfileSkip;
	const auto user = _peer->asUser();
	const auto hasNowPlayingSlot = !_savedMessages
		&& user
		&& !user->isBot()
		&& !_topic
		&& !_sublist;
	if (!hasNowPlayingSlot) {
		Ui::AddSkip(result.data(), skip);
	}
	auto blocks = Ui::VerticalBlocks(result.data(), {
		.skip = skip,
		.duration = st::infoSlideDuration,
	});
	if (_topic && _topic->creating()) {
		Ui::AddSkip(result.data(), skip);
		return result;
	}

	if (hasNowPlayingSlot) {
		AddNowPlayingBlock(result.data(), blocks, _controller, user, skip);
	}

	if (!_savedMessages) {
		AddDetailsBlocks(
			blocks,
			_controller,
			_peer,
			_topic,
			_sublist,
			origin);
	}

	const auto thirdColumn = (_controller->wrap() == Wrap::Side);
	const auto bot = (_topic || _sublist) ? nullptr : _peer->asBot();
	const auto tabs = UseProfileMediaTabs() && !thirdColumn;
	auto sharedTracker = Ui::MultiSlideTracker();
	if (!tabs) {
		auto sharedMediaWidget = SetupSharedMediaClassic(
			result.data(),
			_controller,
			_peer,
			_topic,
			_sublist,
			_migrated,
			sharedTracker);
		const auto raw = sharedMediaWidget.data();
		_sharedMediaWrap = raw;
		blocks.addSeparator();
		blocks.add(std::move(sharedMediaWidget));
	}

	const auto appendSharedTabs = [&](auto &tabs) {
		using namespace rpl::mappers;
		const auto tabsPeer = _sublist ? _sublist->sublistPeer() : _peer;
		const auto topicRootId = _topic ? _topic->rootId() : MsgId();
		const auto monoforumPeerId = _sublist
			? _sublist->sublistPeer()->id
			: PeerId();
		const auto countValue = [&](Storage::SharedMediaType type) {
			return SharedMediaCountValue(
				_peer,
				topicRootId,
				monoforumPeerId,
				_migrated,
				type);
		};
		const auto addTab = [&](Storage::SharedMediaType type) {
			tabs.push_back(MakeMediaTabDescriptor(
				type,
				countValue(type) | rpl::map(_1 > 0)));
		};
		const auto addMediaTabs = [&] {
			using Type = Storage::SharedMediaType;
			tabs.push_back(MakeMediaTabDescriptor(
				Type::PhotoVideo,
				rpl::combine(
					MediaTabsExpandedValue(),
					countValue(Type::Photo),
					countValue(Type::Video)
				) | rpl::map([](bool expanded, int photos, int videos) {
					return !expanded && (photos + videos > 0);
				})));
			const auto addSplit = [&](Type type) {
				tabs.push_back(MakeMediaTabDescriptor(
					type,
					rpl::combine(
						MediaTabsExpandedValue(),
						countValue(type)
					) | rpl::map([](bool expanded, int count) {
						return expanded && (count > 0);
					})));
			};
			addSplit(Type::Photo);
			addSplit(Type::Video);
		};
		if (_savedMessages) {
			tabs.push_back(MakeChatsTabDescriptor());
		}
		if (!_topic && !_savedMessages) {
			tabs.push_back(MakeStoriesTabDescriptor(tabsPeer));
		}
		if (!_topic && !_savedMessages && !_sublist) {
			tabs.push_back(MakeGiftsTabDescriptor(_peer));
		}
		if ((_peer->isChat() || _peer->isMegagroup())
			&& !_peer->isMonoforum()
			&& !_topic
			&& !_sublist) {
			tabs.push_back(MakeMembersTabDescriptor(
				_peer,
				MembersInTabValue(_peer)));
		}
		addMediaTabs();
		if (!_topic && !_savedMessages) {
			tabs.push_back(MakeSavedTabDescriptor(tabsPeer));
		}
		addTab(Storage::SharedMediaType::File);
		addTab(Storage::SharedMediaType::Link);
		addTab(Storage::SharedMediaType::MusicFile);
		tabs.push_back(MakePollsTabDescriptor(
			countValue(Storage::SharedMediaType::Poll) | rpl::map(_1 > 0)));
		addTab(Storage::SharedMediaType::RoundVoiceFile);
		addTab(Storage::SharedMediaType::GIF);
		if (!_topic && !_sublist && !_savedMessages) {
			if (const auto user = _peer->asUser()) {
				tabs.push_back(MakeCommonGroupsTabDescriptor(user));
			}
			if ((_peer->asBot() || _peer->asBroadcast())
				&& !AyuSettings::getInstance().hideSimilarChannels()) {
				tabs.push_back(MakeSimilarPeersTabDescriptor(_peer));
			}
		}
	};
	const auto addTabsHost = [&] {
		auto descriptors = std::vector<MediaTabDescriptor>();
		if (bot) {
			descriptors.push_back(MakeBotMediaPreviewsTab(bot));
		}
		if (tabs) {
			appendSharedTabs(descriptors);
		}
		auto tabsHost = object_ptr<TabsHost>(
			result.data(),
			TabsHost::Descriptor{
				.context = MediaTabContext{
					.controller = _controller,
					.peer = _peer,
					.topic = _topic,
					.sublist = _sublist,
					.migrated = _migrated,
					.onlineCountChanged = [this](int count) {
						_onlineCount.fire_copy(count);
					},
				},
				.tabs = std::move(descriptors),
			});
		const auto raw = tabsHost.data();
		_tabsHost = raw;
		raw->scrollToRequests(
		) | rpl::on_next([this, raw](Ui::ScrollToRequest request) {
			const auto shift = MapFrom(this, raw, QPoint()).y();
			_scrollToRequests.fire({
				request.ymin + shift,
				(request.ymax < 0) ? -1 : (request.ymax + shift),
			});
		}, raw->lifetime());
		blocks.addSeparator();
		blocks.add(std::move(tabsHost));
	};
	if (_topic || _sublist || _savedMessages) {
		if (tabs) {
			addTabsHost();
			if (_savedMessages) {
				// The bar is pinned at its minimum height there, so the
				// tabs behave as docked from the very start.
				_tabsDocked = true;
			}
		}
		Ui::AddSkip(result.data(), skip);
		return result;
	}
	blocks.addSeparator();
	blocks.add(SetupChannelMembersAndManage(
		_controller,
		result.data(),
		_peer));
	blocks.addSeparator();
	AddActionsBlocks(blocks, _controller, _peer);
	if ((_peer->isChat() || _peer->isMegagroup())
		&& !_peer->isMonoforum()) {
		auto shown = [&]() -> rpl::producer<bool> {
			if (!tabs) {
				return rpl::single(true);
			}
			return MembersInTabValue(_peer) | rpl::map([](bool inTab) {
				return !inTab;
			});
		}();
		blocks.addSeparator();
		blocks.add(makeMembersPart(result.data(), std::move(shown)));
	}
	if (tabs || bot) {
		addTabsHost();
	}
	Ui::AddSkip(result.data(), skip);
	return result;
}

Ui::VerticalBlocks::Part InnerWidget::makeMembersPart(
		not_null<QWidget*> parent,
		rpl::producer<bool> shown) {
	auto wrap = object_ptr<Ui::SlideWrap<Ui::VerticalLayout>>(
		parent,
		object_ptr<Ui::VerticalLayout>(parent));
	const auto raw = wrap.data();
	const auto inner = raw->entity();
	const auto toggled = raw->lifetime().make_state<rpl::variable<bool>>();
	raw->toggleOn(toggled->value(), anim::type::instant);

	using namespace rpl::mappers;
	std::move(
		shown
	) | rpl::filter(_1) | rpl::take(1) | rpl::on_next([=] {
		_members = inner->add(object_ptr<Members>(inner, _controller));
		_members->scrollToRequests(
		) | rpl::on_next([this](Ui::ScrollToRequest request) {
			auto min = (request.ymin < 0)
				? request.ymin
				: MapFrom(this, _members, QPoint(0, request.ymin)).y();
			auto max = (request.ymin < 0)
				? MapFrom(this, _members, QPoint()).y()
				: (request.ymax < 0)
				? request.ymax
				: MapFrom(this, _members, QPoint(0, request.ymax)).y();
			_scrollToRequests.fire({ min, max });
		}, _members->lifetime());
		_members->onlineCountValue(
		) | rpl::on_next([=](int count) {
			_onlineCount.fire_copy(count);
		}, _members->lifetime());
		_members->fullCountValue(
		) | rpl::on_next([=](int count) {
			*toggled = (count > 0);
		}, _members->lifetime());
	}, raw->lifetime());
	return {
		.widget = std::move(wrap),
		.shown = raw->toggledValue(),
	};
}

int InnerWidget::countDesiredHeight() const {
	return _content->height() + (_members
		? (_members->desiredHeight() - _members->height())
		: 0);
}

void InnerWidget::visibleTopBottomUpdated(
		int visibleTop,
		int visibleBottom) {
	setChildVisibleTopBottom(_content, visibleTop, visibleBottom);
	if (_tabsHost) {
		const auto top = MapFrom(this, _tabsHost, QPoint()).y();
		if (!_clampingTabsScroll && (top > 0) && _tabsHost->searching()) {
			const auto offDock = _tabsHost->searchContentFits()
				? (visibleTop != top)
				: (visibleTop < top);
			if (offDock) {
				_clampingTabsScroll = true;
				_scrollToRequests.fire({ top, -1 });
				_clampingTabsScroll = false;
				return;
			}
		}
		_tabsHost->setVisibleRegion(visibleTop - top, visibleBottom - top);
		_tabsDocked = _savedMessages
			|| ((top > 0) && (visibleTop >= top));
	}
}

void InnerWidget::saveState(not_null<Memento*> memento) {
	if (_members) {
		memento->setMembersState(_members->saveState());
	}
	if (_tabsHost) {
		memento->setTabsState(_tabsHost->saveState());
	}
}

void InnerWidget::restoreState(not_null<Memento*> memento) {
	if (_members) {
		_members->restoreState(memento->membersState());
	}
	if (_sharedMediaWrap) {
		_sharedMediaWrap->finishAnimating();
	}
	if (_tabsHost) {
		_tabsHost->restoreState(memento->tabsState());
	}
}

rpl::producer<Ui::ScrollToRequest> InnerWidget::scrollToRequests() const {
	return _scrollToRequests.events();
}

rpl::producer<int> InnerWidget::desiredHeightValue() const {
	return _desiredHeight.value();
}

int InnerWidget::resizeGetHeight(int newWidth) {
	_inResize = true;
	auto guard = gsl::finally([&] { _inResize = false; });

	_content->resizeToWidth(newWidth);
	_content->moveToLeft(0, 0);
	updateDesiredHeight();
	return _content->heightNoMargins();
}

void InnerWidget::enableBackButton() {
	_backToggles.force_assign(true);
}

void InnerWidget::showFinished() {
	_showFinished.fire({});
}

void InnerWidget::checkBeforeCloseByEscape(Fn<void()> close) {
	if (const auto top = _topBar.get()) {
		top->checkBeforeCloseByEscape(std::move(close));
	} else {
		close();
	}
}

bool InnerWidget::searchAvailable() const {
	const auto top = _topBar.get();
	return top && top->searchAvailable();
}

void InnerWidget::showSearch() {
	if (const auto top = _topBar.get()) {
		top->showSearch();
	}
}

bool InnerWidget::hasFlexibleTopBar() const {
	return true;
}

base::weak_qptr<Ui::RpWidget> InnerWidget::createPinnedToTop(
		not_null<Ui::RpWidget*> parent) {
	const auto shown = _sublist ? _sublist->sublistPeer().get() : _peer.get();
	const auto content = Ui::CreateChild<TopBar>(
		parent,
		TopBar::Descriptor{
			.controller = _controller->parentController(),
			.key = _controller->key(),
			.wrap = _controller->wrapValue(),
			.peer = _sublist ? shown : nullptr,
			.backToggles = _backToggles.value(),
			.showFinished = _showFinished.events(),
			.customStatus = (_savedMessages
				? SavedChatsCountStatus(&_peer->session())
				: rpl::producer<TextWithEntities>()),
			.showSavedMusic = [controller = _controller, shown] {
				controller->showSection(Info::Saved::MakeMusic(shown));
			},
		});
	content->backRequest(
	) | rpl::start_to_stream(_backClicks, content->lifetime());
	content->setOnlineCount(_onlineCount.events());
	if (_tabsHost) {
		content->bindActiveTab(
			_tabsHost->activeTabBindings(),
			_tabsDocked.value());
	} else if (_members
		&& UseProfileMediaTabs()
		&& (_controller->wrap() == Wrap::Side)) {
		const auto members = _members;
		content->setupStandaloneGroupControl(
			members->groupByRoleValue(),
			members->groupByRoleAvailableValue(),
			members->rowsVisibleValue(),
			crl::guard(members, [=](bool grouped) {
				members->setGroupByRole(grouped);
			}));
	}
	_topBar = content;
	return base::make_weak(not_null<Ui::RpWidget*>{ content });
}

base::weak_qptr<Ui::RpWidget> InnerWidget::createPinnedToBottom(
		not_null<Ui::RpWidget*> parent) {
	return nullptr;
}

} // namespace Profile
} // namespace Info
