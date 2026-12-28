// This is the source code of KomaruGram for Desktop.
//
// The C API of the Rust crate in Telegram/rust/komaru_core. Keep the
// structs in sync with src/db.rs and the functions with src/ffi.rs.
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct KomaruBytes {
	const char *data;
	size_t size;
} KomaruBytes;

typedef struct KomaruMessage {
	int64_t fakeId;
	int64_t userId;
	int64_t dialogId;
	int64_t groupedId;
	int64_t peerId;
	int64_t fromId;
	int64_t topicId;
	int32_t messageId;
	int32_t date;
	int32_t flags;
	int32_t editDate;
	int32_t views;
	int32_t fwdFlags;
	int64_t fwdFromId;
	KomaruBytes fwdName;
	int32_t fwdDate;
	KomaruBytes fwdPostAuthor;
	int32_t replyFlags;
	int32_t replyMessageId;
	int64_t replyPeerId;
	int32_t replyTopId;
	uint8_t replyForumTopic;
	KomaruBytes replySerialized;
	int32_t entityCreateDate;
	KomaruBytes text;
	KomaruBytes textEntities;
	KomaruBytes mediaPath;
	KomaruBytes hqThumbPath;
	int32_t documentType;
	KomaruBytes documentSerialized;
	KomaruBytes thumbsSerialized;
	KomaruBytes documentAttributesSerialized;
	KomaruBytes mimeType;
} KomaruMessage;

typedef struct KomaruRegexFilter {
	KomaruBytes id;
	KomaruBytes text;
	uint8_t enabled;
	uint8_t reversed;
	uint8_t caseInsensitive;
	uint8_t hasDialogId;
	int64_t dialogId;
} KomaruRegexFilter;

typedef struct KomaruFilterExclusion {
	int64_t fakeId;
	int64_t dialogId;
	KomaruBytes filterId;
} KomaruFilterExclusion;

// Rows passed to a sink are valid only during the call.
typedef void (*KomaruMessageSink)(void *context, const KomaruMessage *row);
typedef void (*KomaruFilterSink)(void *context, const KomaruRegexFilter *row);
typedef void (*KomaruExclusionSink)(
	void *context,
	const KomaruFilterExclusion *row);

typedef void (*KomaruLogger)(const char *text, size_t size);

enum {
	KomaruFiltersAll = 0,
	KomaruFiltersShared = 1,
	KomaruFiltersForDialog = 2,
	KomaruFiltersExcludedForDialog = 3,
};

void komaru_set_logger(KomaruLogger logger);

void komaru_db_initialize(const char *path, size_t size);

void komaru_db_add_message(uint8_t edited, const KomaruMessage *message);
void komaru_db_edited_messages(
	int64_t userId,
	int64_t dialogId,
	int64_t messageId,
	int64_t minId,
	int64_t maxId,
	int64_t limit,
	KomaruMessageSink sink,
	void *context);
uint8_t komaru_db_has_revisions(
	int64_t userId,
	int64_t dialogId,
	int64_t messageId);

void komaru_db_deleted_messages(
	int64_t userId,
	int64_t dialogId,
	int64_t topicId,
	int64_t minId,
	int64_t maxId,
	int64_t limit,
	const char *query,
	size_t querySize,
	KomaruMessageSink sink,
	void *context);
uint8_t komaru_db_has_deleted_messages(
	int64_t userId,
	int64_t dialogId,
	int64_t topicId);
typedef void (*KomaruMessageIdSink)(void *context, int32_t id);
void komaru_db_deleted_ids(
	int64_t userId,
	int64_t dialogId,
	KomaruMessageIdSink sink,
	void *context);
void komaru_db_remove_deleted_message(
	int64_t userId,
	int64_t dialogId,
	int64_t messageId);
void komaru_db_clear_deleted_messages(
	int64_t userId,
	int64_t dialogId,
	int64_t topicId);

void komaru_db_filters(
	int32_t which,
	int64_t dialogId,
	KomaruFilterSink sink,
	void *context);
void komaru_db_exclusions(KomaruExclusionSink sink, void *context);
void komaru_db_put_filter(const KomaruRegexFilter *filter);
void komaru_db_update_filter(const KomaruRegexFilter *filter);
void komaru_db_delete_filter(const char *id, size_t size);
void komaru_db_add_exclusion(
	int64_t dialogId,
	const char *filterId,
	size_t size);
void komaru_db_delete_exclusions_of_filter(const char *filterId, size_t size);
void komaru_db_delete_exclusion(
	int64_t dialogId,
	const char *filterId,
	size_t size);
void komaru_db_delete_all_filters();
void komaru_db_delete_all_exclusions();
uint8_t komaru_db_has_filters();
uint8_t komaru_db_has_per_dialog_filters();

// All enabled filters of the database, matched in linear time. The sink gets
// those that need ICU, like lookaround or backreferences.
typedef struct KomaruFilterSet KomaruFilterSet;
KomaruFilterSet *komaru_filter_set_new(KomaruFilterSink sink, void *context);
uint8_t komaru_filter_set_find(
	const KomaruFilterSet *set,
	int64_t dialogId,
	const char *text,
	size_t size);
void komaru_filter_set_free(KomaruFilterSet *set);

// Byte ranges of a JPEG or MP4 that tell where, when and with what it was taken.
typedef void (*KomaruRangeSink)(void *context, int64_t offset, int64_t size);
void komaru_metadata_find(
	const char *path,
	size_t size,
	KomaruRangeSink sink,
	void *context);

// "#rgb" and "#rrggbb" in UTF-16 text: where each ends and its digit count.
typedef void (*KomaruColorSink)(void *context, size_t end, size_t digits);
void komaru_color_find(
	const uint16_t *text,
	size_t size,
	KomaruColorSink sink,
	void *context);

// Completes "1 gram =" into out as UTF-8, gives its size or 0 for none.
typedef double (*KomaruRateLookup)(
	void *context,
	const char *coin,
	size_t coinSize,
	const char *fiat,
	size_t fiatSize);
size_t komaru_rate_completion(
	const char *query,
	size_t size,
	KomaruRateLookup lookup,
	void *context,
	char *out,
	size_t capacity);

size_t komaru_rate_completion_ex(
	const char *query,
	size_t size,
	const char *defaultCurrency,
	size_t defaultCurrencySize,
	uint8_t imperial,
	KomaruRateLookup lookup,
	void *context,
	char *out,
	size_t capacity);

// MTProto proxy secrets in UTF-16: hex or base64url.
enum {
	KomaruProxySecretValid = 0,
	KomaruProxySecretUnsupported = 1,
	KomaruProxySecretIncorrect = 2,
	KomaruProxySecretInvalid = 3,
};
uint8_t komaru_proxy_secret_status(const uint16_t *text, size_t size);

// Gives the decoded size, at most the size of the text, or 0 for none.
size_t komaru_proxy_secret_decode(
	const uint16_t *text,
	size_t size,
	uint8_t *out,
	size_t capacity);

// The canonical part of a WEB proxy base path, empty for the host root.
// Gives 0 when the path is not allowed.
uint8_t komaru_proxy_base_path(
	const uint16_t *text,
	size_t size,
	size_t *offset,
	size_t *length);

// Whether a host after QUrl::toAce may serve a WEB proxy.
uint8_t komaru_proxy_web_host(const uint16_t *text, size_t size);

// The functions below give the size put into out or 0 for none.
// The bridge capability takes 43 bytes.
size_t komaru_proxy_capability(
	KomaruBytes host,
	KomaruBytes path,
	KomaruBytes key,
	char *out,
	size_t capacity);

// The marked secret of a WEB proxy link that has a base path. Encoding needs
// at most 2 * size + 4 bytes, decoding to hex needs 2 * size.
size_t komaru_proxy_link_secret_encode(
	const uint16_t *text,
	size_t size,
	char *out,
	size_t capacity);
size_t komaru_proxy_link_secret_decode(
	const uint16_t *text,
	size_t size,
	char *out,
	size_t capacity);

typedef void (*KomaruTextSink)(
	void *context,
	int32_t index,
	const char *data,
	size_t size);

// Changes that a filters backup would make to the database.
typedef struct KomaruFilterImport KomaruFilterImport;
typedef struct KomaruFilterImportCounts {
	int32_t newFilters;
	int32_t removedFilters;
	int32_t updatedFilters;
	int32_t newExclusions;
	int32_t removedExclusions;
} KomaruFilterImportCounts;
typedef void (*KomaruPeerSink)(
	void *context,
	uint8_t hasDialogId,
	int64_t dialogId,
	const char *hint,
	size_t size);

// Gives null when the data is not a JSON object.
KomaruFilterImport *komaru_filter_import_new(
	const char *data,
	size_t size,
	KomaruFilterImportCounts *counts);
void komaru_filter_import_peers(
	const KomaruFilterImport *changes,
	KomaruPeerSink sink,
	void *context);
void komaru_filter_import_apply(const KomaruFilterImport *changes);
void komaru_filter_import_free(KomaruFilterImport *changes);

typedef struct KomaruDialogName {
	int64_t dialogId;
	KomaruBytes name;
} KomaruDialogName;
void komaru_filters_export(
	const KomaruDialogName *peers,
	size_t count,
	KomaruTextSink sink,
	void *context);

// Badge and status lists, with colors as ARGB and periods in milliseconds.
typedef struct KomaruBadge {
	uint64_t id;
	uint32_t face;
	uint32_t particles;
	uint8_t faceTheme;
	uint8_t particlesTheme;
} KomaruBadge;
typedef void (*KomaruBadgeSink)(void *context, const KomaruBadge *badge);
void komaru_badges_parse(
	const char *data,
	size_t size,
	KomaruBadgeSink sink,
	void *context);

typedef struct KomaruStatusRef {
	KomaruBytes set;
	int32_t index;
	uint64_t id;
	uint8_t random;
} KomaruStatusRef;
typedef void (*KomaruStatusSink)(
	void *context,
	uint64_t id,
	int64_t period,
	const char *text,
	size_t size,
	const KomaruStatusRef *refs,
	size_t count);
void komaru_statuses_parse(
	const char *data,
	size_t size,
	size_t limit,
	KomaruStatusSink sink,
	void *context);

// The badge map of AyuGram. Gives 0 when the data is not a JSON object.
enum {
	KomaruMapDevelopers = 0,
	KomaruMapOfficialChannels = 1,
	KomaruMapSupporters = 2,
	KomaruMapSupporterChannels = 3,
};
enum {
	KomaruDonateUsername = 0,
	KomaruDonateUsd = 1,
	KomaruDonateTon = 2,
	KomaruDonateRub = 3,
};
typedef struct KomaruBadgeMapSinks {
	void (*id)(void *context, int32_t kind, int64_t id);
	void (*badge)(
		void *context,
		int64_t id,
		int64_t documentId,
		const char *text,
		size_t size);
	KomaruTextSink donate;
} KomaruBadgeMapSinks;
uint8_t komaru_badge_map_parse(
	const char *data,
	size_t size,
	const KomaruBadgeMapSinks *sinks,
	void *context);

// Fields of an exteraGram now playing answer, none when nothing plays.
enum {
	KomaruTrackTitle = 0,
	KomaruTrackArtist = 1,
	KomaruTrackAlbum = 2,
	KomaruTrackPlatform = 3,
	KomaruTrackUrl = 4,
	KomaruTrackCover = 5,
};
void komaru_now_playing_parse(
	const char *data,
	size_t size,
	KomaruTextSink sink,
	void *context);

// The functions below that give uint8_t call the sink once or give 0.
uint8_t komaru_artwork_find(
	KomaruBytes data,
	KomaruBytes title,
	KomaruBytes artist,
	KomaruTextSink sink,
	void *context);

// What plays by Last.fm or stats.fm, with the fields above.
enum {
	KomaruServiceLastFm = 0,
	KomaruServiceStatsFm = 1,
};
enum {
	KomaruPlayingFailed = 0,
	KomaruPlayingNothing = 1,
	KomaruPlayingTrack = 2,
};
int32_t komaru_track_parse(
	int32_t service,
	const char *data,
	size_t size,
	KomaruTextSink sink,
	void *context,
	int32_t *duration);

// The length of a song in seconds, 0 when unknown.
int32_t komaru_lastfm_duration(const char *data, size_t size);

uint8_t komaru_song_matches(
	KomaruBytes title,
	KomaruBytes performer,
	KomaruBytes wantedTitle,
	KomaruBytes wantedArtist,
	uint8_t loose);

// The profile bio with the song in it, the limit is in UTF-16 units.
void komaru_now_playing_bio(
	KomaruBytes artist,
	KomaruBytes title,
	KomaruBytes about,
	size_t limit,
	KomaruTextSink sink,
	void *context);

// The file of bios replaced by now playing. An update gives its new content
// or 0 when nothing changes.
uint8_t komaru_bio_backup_find(
	KomaruBytes data,
	uint64_t userId,
	KomaruTextSink sink,
	void *context);
uint8_t komaru_bio_backup_update(
	KomaruBytes data,
	uint64_t userId,
	KomaruBytes bio,
	KomaruTextSink sink,
	void *context);

// The cover of a song in an iTunes answer.
uint8_t komaru_cover_find(
	KomaruBytes data,
	KomaruBytes performer,
	KomaruBytes title,
	uint8_t large,
	KomaruTextSink sink,
	void *context);

// What plugins may do. Get gives -1 when the user was not asked yet, set and
// forget give the file to save.
void komaru_permissions_read(const char *data, size_t size);
int32_t komaru_permission_get(KomaruBytes plugin, KomaruBytes action);
void komaru_permission_set(
	KomaruBytes plugin,
	KomaruBytes action,
	uint8_t allowed,
	KomaruTextSink sink,
	void *context);
void komaru_permission_allow_once(KomaruBytes plugin, KomaruBytes action);
uint8_t komaru_permissions_forget(
	KomaruBytes plugin,
	KomaruTextSink sink,
	void *context);

// Dollar prices from jsDelivr or, with coins set, from CoinGecko. The live
// flag marks currencies that CoinGecko covers.
typedef void (*KomaruPriceSink)(
	void *context,
	const char *code,
	size_t size,
	double price,
	uint8_t live);
void komaru_prices_parse(
	const char *data,
	size_t size,
	uint8_t coins,
	KomaruPriceSink sink,
	void *context);

// The Gram price or 0.
enum {
	KomaruGramOkx = 0,
	KomaruGramCoinGecko = 1,
	KomaruGramCoinMarketCap = 2,
};
double komaru_gram_price(int32_t source, const char *data, size_t size);

void komaru_google_request(
	KomaruBytes text,
	KomaruBytes from,
	KomaruBytes to,
	KomaruTextSink sink,
	void *context);
uint8_t komaru_google_parse(
	const char *data,
	size_t size,
	KomaruTextSink sink,
	void *context);
uint8_t komaru_yandex_parse(
	const char *data,
	size_t size,
	KomaruTextSink sink,
	void *context);

// Piles of combining marks and direction overrides in UTF-16 text.
void komaru_zalgo_find(
	const uint16_t *text,
	size_t size,
	KomaruRangeSink sink,
	void *context);

uint8_t komaru_preview_host(
	const char *host,
	size_t size,
	KomaruTextSink sink,
	void *context);

// Telegram's WebSocket servers for a data center in the order to try.
void komaru_ws_hosts(
	int32_t dc,
	uint8_t media,
	KomaruBytes prefix,
	KomaruBytes mediaSuffix,
	KomaruBytes domain,
	KomaruBytes preferred,
	KomaruTextSink sink,
	void *context);

// The endpoint settings found in the tg-ws-proxy source.
enum {
	KomaruWsPath = 0,
	KomaruWsPrefix = 1,
	KomaruWsDomain = 2,
};
void komaru_ws_endpoint(
	const char *data,
	size_t size,
	KomaruTextSink sink,
	void *context);

// Obfuscated2 between a local MTProto client and a WebSocket server.
typedef struct KomaruWsSession KomaruWsSession;
KomaruWsSession *komaru_ws_session_new(
	const uint8_t *secret16,
	const uint8_t *header64);
int32_t komaru_ws_session_dc(const KomaruWsSession *session, uint8_t *media);

// Gives 0 when other random bytes are needed.
uint8_t komaru_ws_session_connect(
	KomaruWsSession *session,
	const uint8_t *random64,
	uint8_t *header64);

// These convert the data in place. The last one takes the server's bytes and
// leaves the client's.
uint8_t komaru_ws_session_from_client(
	KomaruWsSession *session,
	uint8_t *data,
	size_t size);
uint8_t komaru_ws_session_to_upstream(
	KomaruWsSession *session,
	uint8_t *data,
	size_t size);
uint8_t komaru_ws_session_to_client(
	KomaruWsSession *session,
	uint8_t *data,
	size_t size);
void komaru_ws_session_free(KomaruWsSession *session);

// MTProto. The lower 64 bits of an authorization key's SHA1.
uint64_t komaru_mtp_key_id(const uint8_t *key256);

// The AES key and IV of a message by its key, old is MTProto 1.0.
void komaru_mtp_message_keys(
	uint8_t old,
	const uint8_t *key256,
	const uint8_t *message16,
	uint8_t send,
	uint8_t *aesKey32,
	uint8_t *aesIv32);

// AES-256-IGE, the source and the target may be the same.
void komaru_mtp_ige(
	uint8_t encrypt,
	const uint8_t *source,
	uint8_t *target,
	size_t size,
	const uint8_t *key32,
	const uint8_t *iv32);

// AES-256-CTR in place, keeps its position in the iv, used and last.
void komaru_mtp_ctr(
	uint8_t *data,
	size_t size,
	const uint8_t *key32,
	uint8_t *iv16,
	uint32_t *used,
	uint8_t *last16);

// The full length of a TCP packet, -1 when more bytes are needed, -2 when
// it is wrong.
int32_t komaru_mtp_packet_length(
	uint8_t padded,
	const uint8_t *data,
	size_t size);

// Puts the header at the end of four bytes and gives its size.
int32_t komaru_mtp_abridged_header(uint32_t count, uint8_t *header4);

// Gives where the last full frame ends, -1 when the frames are wrong.
typedef void (*KomaruFrameSink)(
	void *context,
	uint8_t type,
	uint32_t stream,
	const uint8_t *payload,
	size_t size);
int64_t komaru_web_frames_parse(
	const uint8_t *data,
	size_t size,
	size_t limit,
	KomaruFrameSink sink,
	void *context);

uint8_t komaru_mtp_factorize(uint64_t pq, uint64_t *p, uint64_t *q);

// The first bytes of a connection, made from random ones in place, and what
// to send and to receive with. Gives 0 when other random bytes are needed.
// The secret has 16 bytes or is null.
typedef struct KomaruCtrState {
	uint8_t key[32];
	uint8_t iv[16];
} KomaruCtrState;
uint8_t komaru_mtp_obfuscate(
	uint8_t *header64,
	uint32_t protocol,
	int16_t dcId,
	const uint8_t *secret16,
	KomaruCtrState *send,
	KomaruCtrState *receive);

// The exchange of an authorization key. The data of p_q_inner_data gets
// ready for RSA by a random key.
void komaru_mtp_wrap_inner(
	const uint8_t *data192,
	const uint8_t *key32,
	uint8_t *result256);
void komaru_mtp_answer_keys(
	const uint8_t *newNonce32,
	const uint8_t *serverNonce16,
	uint8_t *aesKey32,
	uint8_t *aesIv32);

// Encrypts in place. The buffer has 20 free bytes, the data, then random
// bytes up to a full 16 byte block.
uint8_t komaru_mtp_seal_answer(
	uint8_t *buffer,
	size_t size,
	size_t dataSize,
	const uint8_t *aesKey32,
	const uint8_t *aesIv32);

// Encrypts a message by MTProto 1.0 in place and gives its key.
uint8_t komaru_mtp_seal_old(
	uint8_t *buffer,
	size_t size,
	size_t dataSize,
	const uint8_t *key256,
	uint8_t *messageKey16);

// Whether an MTProto proxy secret of these bytes can be used.
uint8_t komaru_mtp_secret_valid(const uint8_t *secret, size_t size);

// The addresses of data centers.
typedef struct KomaruDcOptions KomaruDcOptions;
typedef struct KomaruDcEndpoint {
	int32_t id;
	int32_t flags;
	int32_t port;
	KomaruBytes ip;
	KomaruBytes secret;
} KomaruDcEndpoint;
typedef struct KomaruDcKey {
	int32_t id;
	KomaruBytes n;
	KomaruBytes e;
} KomaruDcKey;

typedef void (*KomaruDcIdSink)(void *context, int32_t id);
typedef void (*KomaruDcKeySink)(void *context, const KomaruDcKey *key);
typedef void (*KomaruDcEndpointSink)(
	void *context,
	uint8_t ipv6,
	uint8_t http,
	const KomaruDcEndpoint *endpoint);

// A copy of the other options, empty ones when they are null.
KomaruDcOptions *komaru_dc_options_new(const KomaruDcOptions *other);
void komaru_dc_options_free(KomaruDcOptions *options);
void komaru_dc_options_built_in(KomaruDcOptions *options, uint8_t test);
void komaru_dc_options_add(
	KomaruDcOptions *options,
	const KomaruDcEndpoint *endpoint);

// These give the ids of the data centers whose addresses have changed.
void komaru_dc_options_update(
	KomaruDcOptions *options,
	const KomaruDcEndpoint *endpoints,
	size_t count,
	uint8_t overwrite,
	KomaruDcIdSink sink,
	void *context);
void komaru_dc_options_merge(
	KomaruDcOptions *options,
	KomaruDcOptions *other,
	KomaruDcIdSink sink,
	void *context);

void komaru_dc_options_serialize(
	const KomaruDcOptions *options,
	const KomaruDcKey *keys,
	size_t count,
	KomaruTextSink sink,
	void *context);

// Gives 0 when the data is wrong.
uint8_t komaru_dc_options_read(
	KomaruDcOptions *options,
	const uint8_t *data,
	size_t size,
	KomaruDcKeySink sink,
	void *context);
void komaru_dc_options_config_ids(
	const KomaruDcOptions *options,
	KomaruDcIdSink sink,
	void *context);

// The types here are the values of MTP::DcType.
int32_t komaru_dc_options_type(
	const KomaruDcOptions *options,
	int32_t shiftedDcId);
void komaru_dc_options_lookup(
	const KomaruDcOptions *options,
	int32_t dcId,
	int32_t type,
	uint8_t throughProxy,
	KomaruDcEndpointSink sink,
	void *context);

// The .tdesktop-endpoints file. Gives 0 and the wrong line when it can't be
// read, an empty line when there are no addresses.
void komaru_dc_options_text(
	const KomaruDcOptions *options,
	KomaruTextSink sink,
	void *context);
uint8_t komaru_dc_options_read_text(
	KomaruDcOptions *options,
	const uint8_t *data,
	size_t size,
	KomaruDcIdSink changed,
	KomaruTextSink error,
	void *context);

// The TLS look of the connection to a proxy with an 0xEE secret. Gives the
// Client Hello, or null when it can't be made. The keys are three X25519
// public keys in a row.
typedef struct KomaruTls KomaruTls;
typedef void (*KomaruRandomSource)(uint8_t *data, size_t size);
KomaruTls *komaru_tls_new(
	const uint8_t *secret,
	size_t size,
	const uint8_t *keys96,
	int32_t now,
	KomaruRandomSource random,
	KomaruTextSink sink,
	void *context);
void komaru_tls_free(KomaruTls *stream);

// Takes what the socket has received. Gives 0 while the Server Hello isn't
// full, 1 once when it is, 2 afterwards and -1 with an error.
int32_t komaru_tls_feed(
	KomaruTls *stream,
	const uint8_t *data,
	size_t size,
	const char **error);
uint8_t komaru_tls_has_data(const KomaruTls *stream);

// The error is set when a wrong record goes after the bytes read.
size_t komaru_tls_read(
	KomaruTls *stream,
	uint8_t *data,
	size_t size,
	const char **error);
void komaru_tls_records(
	const uint8_t *prefix,
	size_t prefixSize,
	const uint8_t *data,
	size_t size,
	KomaruTextSink sink,
	void *context);

// The files of tdata. The signature is for the data after the header.
void komaru_tdf_signature(
	const uint8_t *data,
	size_t size,
	int32_t version,
	uint8_t *signature16);

// Gives 0 and the place of the data in the file, 1 when the magic is wrong,
// 2 for the version, 3 for the size and 4 for the signature.
int32_t komaru_tdf_open(
	const uint8_t *file,
	size_t size,
	int32_t maxVersion,
	int32_t *version,
	size_t *offset,
	size_t *length);

// Encrypts in place. The target has 16 free bytes, then the data, where the
// first four bytes are free, then random bytes up to a full 16 byte block.
uint8_t komaru_tdf_encrypt(
	uint8_t *target,
	size_t size,
	uint32_t dataSize,
	const uint8_t *key256);

// Decrypts in place all but the first 16 bytes and gives the size of the
// data, -1 when the full size is wrong, -2 for the key, -3 for the data size.
int64_t komaru_tdf_decrypt(uint8_t *data, size_t size, const uint8_t *key256);

// The key of a message, the data is with its padding.
void komaru_mtp_message_key(
	const uint8_t *key256,
	const uint8_t *data,
	size_t size,
	uint8_t send,
	uint8_t *result16);

typedef struct KomaruMtpMessage {
	uint64_t salt;
	uint64_t id;
	uint32_t seq;
	uint32_t size;
} KomaruMtpMessage;

// Decrypts a packet, the target is for all after the first 24 bytes in full
// 16 byte blocks. The message goes after 32 bytes. Gives 0 when all is right,
// 1 for a wrong size, 2 for the key id, 3 for the hash, 4 for the message
// size, 5 for the session and 6 for the message id.
int32_t komaru_mtp_open(
	const uint8_t *packet,
	size_t size,
	const uint8_t *key256,
	uint64_t keyId,
	uint64_t session,
	uint8_t *target,
	size_t targetSize,
	KomaruMtpMessage *message);

// The next message in a container, its data goes after 16 bytes. Gives 0, 1
// when it can't be read, 2 for a wrong id and 3 for a wrong size.
int32_t komaru_mtp_container_next(
	const uint8_t *data,
	size_t size,
	KomaruMtpMessage *message);

// The data of gzip_packed. Gives 0, 1 when it can't be read, 2 when it is
// over the limit, 3 when it can't be unpacked and 4 for a wrong size.
int32_t komaru_mtp_unpack(
	const uint8_t *data,
	size_t size,
	size_t limit,
	KomaruTextSink sink,
	void *context);

// The results are the values of ReceivedIdsManager.
typedef struct KomaruReceivedIds KomaruReceivedIds;
KomaruReceivedIds *komaru_received_ids_new(void);
void komaru_received_ids_free(KomaruReceivedIds *ids);
int32_t komaru_received_ids_register(
	KomaruReceivedIds *ids,
	uint64_t id,
	uint8_t needAck);
int32_t komaru_received_ids_lookup(const KomaruReceivedIds *ids, uint64_t id);
void komaru_received_ids_shrink(KomaruReceivedIds *ids);
void komaru_received_ids_clear(KomaruReceivedIds *ids);

// The records of an answer of DNS over HTTPS, the time is in seconds.
typedef void (*KomaruDnsSink)(void *context, KomaruBytes data, int64_t ttl);
void komaru_dns_parse(
	const uint8_t *data,
	size_t size,
	KomaruDnsSink sink,
	void *context);

// The encrypted config from an answer of 0 DNS, 1 Remote Config, 2 Realtime
// Database or 3 Firestore. It is opened after RSA.
uint8_t komaru_config_extract(
	int32_t source,
	const uint8_t *data,
	size_t size,
	uint8_t *result256);
typedef void (*KomaruConfigSink)(
	void *context,
	const KomaruDcEndpoint *endpoint);
uint8_t komaru_config_open(
	const uint8_t *config256,
	int32_t now,
	const char *phone,
	size_t phoneSize,
	KomaruConfigSink sink,
	void *context);
uint8_t komaru_http_date(const uint8_t *date, size_t size, int64_t *result);

// Gives the type of an RPC error and then its description, or 0.
uint8_t komaru_rpc_error(
	const char *data,
	size_t size,
	KomaruTextSink sink,
	void *context);

// WebSocket. The size of a right answer to the upgrade request, 0 when more
// bytes are needed and -1 when it is wrong.
int64_t komaru_websocket_upgrade(
	const uint8_t *data,
	size_t size,
	const char *key,
	size_t keySize);

// The first frame, its payload is unmasked in place. Gives 1, 0 when more
// bytes are needed and -1 when the frame is wrong.
int32_t komaru_websocket_next(
	uint8_t *data,
	size_t size,
	uint8_t *opcode,
	size_t *offset,
	size_t *length);
void komaru_websocket_frame(
	const uint8_t *data,
	size_t size,
	uint8_t opcode,
	const uint8_t *mask4,
	KomaruTextSink sink,
	void *context);

// ABI version of komaru_core dynamic module. Bump only on breaking C-ABI change.
#define KOMARU_CORE_ABI_VERSION 1u

uint32_t komaru_core_abi_version(void);
uint32_t komaru_core_version(void);

// The user id inside a sticker or emoji pack id, 0 when unknown.
uint64_t komaru_pack_owner_id(uint64_t id);

// Hard RAM & concurrency budget for FFmpeg hardware decoders.
uint8_t komaru_hw_budget_acquire(size_t key, uint32_t width, uint32_t height);
void komaru_hw_budget_release(size_t key);
uint64_t komaru_hw_budget_used_bytes(void);
uint32_t komaru_hw_budget_active_count(void);

typedef struct AVBufferRef AVBufferRef;
typedef struct KomaruHwDecoder KomaruHwDecoder;
typedef struct KomaruHwDeviceCallbacks {
	AVBufferRef *(*create)(int backend);
	AVBufferRef *(*retain)(const AVBufferRef *buffer);
	void (*release)(AVBufferRef **buffer);
} KomaruHwDeviceCallbacks;

KomaruHwDecoder *komaru_hw_decoder_new(void);
AVBufferRef *komaru_hw_decoder_device(
	KomaruHwDecoder *decoder,
	int backend,
	uint32_t width,
	uint32_t height,
	const KomaruHwDeviceCallbacks *callbacks);
void komaru_hw_decoder_reset(KomaruHwDecoder *decoder);
void komaru_hw_decoder_free(KomaruHwDecoder *decoder);
void komaru_hw_decoder_note_pool(KomaruHwDecoder *decoder, uint32_t slots);

void komaru_media_video_opened(void);
void komaru_media_video_closed(void);
void komaru_media_gpu_frame_opened(void);
void komaru_media_gpu_frame_closed(void *opaque, uint8_t *data);
uint8_t komaru_media_start_capture(void);

#ifdef __cplusplus
} // extern "C"
#endif
