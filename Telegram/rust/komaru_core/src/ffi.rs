//! The C API declared in `include/komaru_core.h`.
//!
//! Rows are handed to C++ through callbacks. The bytes they point to stay
//! valid only during the call, so C++ copies what it keeps.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering::Relaxed;

use crate::backup::Changes;
use crate::db::{self, Bytes, Exclusion, Filter, FilterQuery, Message, MessageKind};
use crate::config;
use crate::dc::{self, Options as DcOptions};
use crate::handshake;
use crate::hw_decode::{DeviceCallbacks, HardwareDecoder};
use crate::log::{self, log, Logger};
use crate::media_stats;
use crate::mtproto::AuthKey;
use crate::filter::Set as FilterSet;
use crate::session::{self, ReceivedIds};
use crate::tls::Stream as TlsStream;
use crate::websocket;
use crate::ws::Session as WsSession;

type MessageSink = unsafe extern "C" fn(context: *mut c_void, row: *const Message);
type FilterSink = unsafe extern "C" fn(context: *mut c_void, row: *const Filter);
type ExclusionSink = unsafe extern "C" fn(context: *mut c_void, row: *const Exclusion);

/// Never lets a panic cross into C++.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        log!("komaru_core: panic caught at the C boundary");
        fallback
    })
}

unsafe fn text<'a>(data: *const u8, size: usize) -> &'a [u8] {
    Bytes { data, size }.get()
}

#[no_mangle]
pub extern "C" fn komaru_set_logger(logger: Option<Logger>) {
    log::set(logger);
}

/// # Safety
/// `path` must point to `size` bytes of UTF-8.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_initialize(path: *const u8, size: usize) {
    let path = String::from_utf8_lossy(text(path, size)).into_owned();
    guard((), || db::initialize(&path))
}

/// # Safety
/// `message` must be a valid row whose bytes are readable.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_add_message(edited: u8, message: *const Message) {
    let Some(message) = message.as_ref() else {
        return;
    };
    let kind = if edited != 0 { MessageKind::Edited } else { MessageKind::Deleted };
    guard((), || db::add_message(kind, message))
}

/// # Safety
/// `sink` is called with `context` for every row.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_edited_messages(
    user_id: i64,
    dialog_id: i64,
    message_id: i64,
    min_id: i64,
    max_id: i64,
    limit: i64,
    sink: MessageSink,
    context: *mut c_void,
) {
    guard((), || {
        db::edited_messages(user_id, dialog_id, message_id, min_id, max_id, limit, &mut |row| {
            sink(context, row)
        })
    })
}

#[no_mangle]
pub extern "C" fn komaru_db_has_revisions(user_id: i64, dialog_id: i64, message_id: i64) -> u8 {
    guard(0, || u8::from(db::has_revisions(user_id, dialog_id, message_id)))
}

/// # Safety
/// `query` must point to `query_size` bytes, `sink` is called with
/// `context` for every row.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_deleted_messages(
    user_id: i64,
    dialog_id: i64,
    topic_id: i64,
    min_id: i64,
    max_id: i64,
    limit: i64,
    query: *const u8,
    query_size: usize,
    sink: MessageSink,
    context: *mut c_void,
) {
    let query = text(query, query_size);
    guard((), || {
        db::deleted_messages(
            user_id,
            dialog_id,
            topic_id,
            min_id,
            max_id,
            limit,
            query,
            &mut |row| sink(context, row),
        )
    })
}

#[no_mangle]
pub extern "C" fn komaru_db_has_deleted_messages(user_id: i64, dialog_id: i64, topic_id: i64) -> u8 {
    guard(0, || u8::from(db::has_deleted_messages(user_id, dialog_id, topic_id)))
}

/// # Safety
/// `sink` is called with `context` for every id.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_deleted_ids(
    user_id: i64,
    dialog_id: i64,
    sink: DcIdSink,
    context: *mut c_void,
) {
    let ids = guard(vec![], || db::deleted_ids(user_id, dialog_id));
    ids.into_iter().for_each(|id| sink(context, id));
}

#[no_mangle]
pub extern "C" fn komaru_db_remove_deleted_message(user_id: i64, dialog_id: i64, message_id: i64) {
    guard((), || db::remove_deleted_message(user_id, dialog_id, message_id))
}

#[no_mangle]
pub extern "C" fn komaru_db_clear_deleted_messages(user_id: i64, dialog_id: i64, topic_id: i64) {
    guard((), || db::clear_deleted_messages(user_id, dialog_id, topic_id))
}

pub const FILTERS_ALL: i32 = 0;
pub const FILTERS_SHARED: i32 = 1;
pub const FILTERS_FOR_DIALOG: i32 = 2;
pub const FILTERS_EXCLUDED_FOR_DIALOG: i32 = 3;

/// # Safety
/// `sink` is called with `context` for every row.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_filters(
    which: i32,
    dialog_id: i64,
    sink: FilterSink,
    context: *mut c_void,
) {
    let query = match which {
        FILTERS_ALL => FilterQuery::All,
        FILTERS_SHARED => FilterQuery::Shared,
        FILTERS_FOR_DIALOG => FilterQuery::ForDialog(dialog_id),
        FILTERS_EXCLUDED_FOR_DIALOG => FilterQuery::ExcludedForDialog(dialog_id),
        _ => return,
    };
    guard((), || db::filters(query, &mut |row| sink(context, row)))
}

/// # Safety
/// `sink` is called with `context` for every row.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_exclusions(sink: ExclusionSink, context: *mut c_void) {
    guard((), || db::exclusions(&mut |row| sink(context, row)))
}

/// # Safety
/// `filter` must be a valid row whose bytes are readable.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_put_filter(filter: *const Filter) {
    if let Some(filter) = filter.as_ref() {
        guard((), || db::put_filter(filter))
    }
}

/// # Safety
/// `filter` must be a valid row whose bytes are readable.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_update_filter(filter: *const Filter) {
    if let Some(filter) = filter.as_ref() {
        guard((), || db::update_filter(filter))
    }
}

/// # Safety
/// `id` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_delete_filter(id: *const u8, size: usize) {
    let id = text(id, size);
    guard((), || db::delete_filter(id))
}

/// # Safety
/// `filter_id` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_add_exclusion(dialog_id: i64, filter_id: *const u8, size: usize) {
    let filter_id = text(filter_id, size);
    guard((), || db::add_exclusion(dialog_id, filter_id))
}

/// # Safety
/// `filter_id` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_delete_exclusions_of_filter(filter_id: *const u8, size: usize) {
    let filter_id = text(filter_id, size);
    guard((), || db::delete_exclusions_of_filter(filter_id))
}

/// # Safety
/// `filter_id` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_db_delete_exclusion(dialog_id: i64, filter_id: *const u8, size: usize) {
    let filter_id = text(filter_id, size);
    guard((), || db::delete_exclusion(dialog_id, filter_id))
}

#[no_mangle]
pub extern "C" fn komaru_db_delete_all_filters() {
    guard((), db::delete_all_filters)
}

#[no_mangle]
pub extern "C" fn komaru_db_delete_all_exclusions() {
    guard((), db::delete_all_exclusions)
}

#[no_mangle]
pub extern "C" fn komaru_db_has_filters() -> u8 {
    guard(0, || u8::from(db::has_filters()))
}

#[no_mangle]
pub extern "C" fn komaru_db_has_per_dialog_filters() -> u8 {
    guard(0, || u8::from(db::has_per_dialog_filters()))
}

/// # Safety
/// `sink` is called with `context` for every filter left to ICU.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_set_new(
    sink: FilterSink,
    context: *mut c_void,
) -> *mut FilterSet {
    let built = guard(None, || {
        let (filters, exclusions) = crate::backup::stored();
        Some(FilterSet::new(filters, exclusions))
    });
    let Some((set, left)) = built else {
        return std::ptr::null_mut();
    };
    for filter in &left {
        let row = Filter {
            id: Bytes::of(&filter.id),
            text: Bytes::of(&filter.text),
            enabled: filter.enabled.into(),
            reversed: filter.reversed.into(),
            case_insensitive: filter.case_insensitive.into(),
            has_dialog_id: filter.dialog_id.is_some().into(),
            dialog_id: filter.dialog_id.unwrap_or(0),
        };
        sink(context, &row);
    }
    Box::into_raw(Box::new(set))
}

/// # Safety
/// `set` comes from komaru_filter_set_new, `data` points to `size` bytes of
/// UTF-8.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_set_find(
    set: *const FilterSet,
    dialog_id: i64,
    data: *const u8,
    size: usize,
) -> u8 {
    let Some(set) = set.as_ref() else {
        return 0;
    };
    let data = text(data, size);
    guard(0, || u8::from(set.find(dialog_id, data)))
}

/// # Safety
/// `set` comes from komaru_filter_set_new and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_set_free(set: *mut FilterSet) {
    if !set.is_null() {
        drop(Box::from_raw(set));
    }
}

type RangeSink = unsafe extern "C" fn(context: *mut c_void, offset: i64, size: i64);
type ColorSink = unsafe extern "C" fn(context: *mut c_void, end: usize, digits: usize);
type RateLookup = unsafe extern "C" fn(
    context: *mut c_void,
    coin: *const u8,
    coin_size: usize,
    fiat: *const u8,
    fiat_size: usize,
) -> f64;

/// # Safety
/// `path` must point to `size` bytes of UTF-8, `sink` is called with
/// `context` for every range.
#[no_mangle]
pub unsafe extern "C" fn komaru_metadata_find(
    path: *const u8,
    size: usize,
    sink: RangeSink,
    context: *mut c_void,
) {
    let path = String::from_utf8_lossy(text(path, size)).into_owned();
    for (offset, size) in guard(Vec::new(), || crate::metadata::find(&path)) {
        sink(context, offset, size);
    }
}

/// # Safety
/// `data` must point to `size` UTF-16 units, `sink` is called with
/// `context` for every color.
#[no_mangle]
pub unsafe extern "C" fn komaru_color_find(
    data: *const u16,
    size: usize,
    sink: ColorSink,
    context: *mut c_void,
) {
    if data.is_null() || size == 0 {
        return;
    }
    let units = std::slice::from_raw_parts(data, size);
    for (end, digits) in guard(Vec::new(), || crate::color::find(units)) {
        sink(context, end, digits);
    }
}

/// # Safety
/// `query` must point to `size` bytes of UTF-8, `out` to `capacity`
/// writable bytes, `lookup` is called with `context` at most once.
#[no_mangle]
pub unsafe extern "C" fn komaru_rate_completion(
    query: *const u8,
    size: usize,
    lookup: RateLookup,
    context: *mut c_void,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let query = String::from_utf8_lossy(text(query, size)).into_owned();
    let result = guard(None, || {
        crate::rates::completion(&query, |coin, fiat| {
            lookup(context, coin.as_ptr(), coin.len(), fiat.as_ptr(), fiat.len())
        })
    });
    match result {
        Some(result) if !out.is_null() && result.len() <= capacity => {
            std::ptr::copy_nonoverlapping(result.as_ptr(), out, result.len());
            result.len()
        }
        _ => 0,
    }
}

/// # Safety
/// `query` must point to `size` bytes of UTF-8, `default_currency` to
/// `default_currency_size` bytes of UTF-8, `out` to `capacity` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_rate_completion_ex(
    query: *const u8,
    size: usize,
    default_currency: *const u8,
    default_currency_size: usize,
    imperial: u8,
    lookup: RateLookup,
    context: *mut c_void,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let query = String::from_utf8_lossy(text(query, size)).into_owned();
    let default_cur = String::from_utf8_lossy(text(default_currency, default_currency_size)).into_owned();
    let result = guard(None, || {
        crate::rates::completion_ex(&query, &default_cur, imperial != 0, |src, dst| {
            lookup(context, src.as_ptr(), src.len(), dst.as_ptr(), dst.len())
        })
    });
    match result {
        Some(result) if !out.is_null() && result.len() <= capacity => {
            std::ptr::copy_nonoverlapping(result.as_ptr(), out, result.len());
            result.len()
        }
        _ => 0,
    }
}

unsafe fn units<'a>(data: *const u16, size: usize) -> &'a [u16] {
    if data.is_null() || size == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(data, size)
    }
}

/// # Safety
/// `data` must point to `size` UTF-16 units.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_secret_status(data: *const u16, size: usize) -> u8 {
    let text = units(data, size);
    guard(crate::proxy::Status::Invalid as u8, || crate::proxy::status(text) as u8)
}

/// # Safety
/// `data` must point to `size` UTF-16 units, `out` to `capacity` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_secret_decode(
    data: *const u16,
    size: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let text = units(data, size);
    let result = guard(Vec::new(), || crate::proxy::secret(text));
    if out.is_null() || result.len() > capacity {
        return 0;
    }
    std::ptr::copy_nonoverlapping(result.as_ptr(), out, result.len());
    result.len()
}

/// # Safety
/// `data` must point to `size` UTF-16 units, `offset` and `length` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_base_path(
    data: *const u16,
    size: usize,
    offset: *mut usize,
    length: *mut usize,
) -> u8 {
    let text = units(data, size);
    let Some(range) = guard(None, || crate::proxy::base_path(text)) else {
        return 0;
    };
    *offset = range.start;
    *length = range.len();
    1
}

unsafe fn put(value: Option<String>, out: *mut u8, capacity: usize) -> usize {
    match value {
        Some(value) if !out.is_null() && value.len() <= capacity => {
            std::ptr::copy_nonoverlapping(value.as_ptr(), out, value.len());
            value.len()
        }
        _ => 0,
    }
}

/// # Safety
/// `data` must point to `size` UTF-16 units.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_web_host(data: *const u16, size: usize) -> u8 {
    let host = units(data, size);
    guard(0, || u8::from(crate::proxy::web_host(host)))
}

/// # Safety
/// `host`, `path` and `key` must be readable, `out` must have `capacity`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_capability(
    host: Bytes,
    path: Bytes,
    key: Bytes,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let host = String::from_utf8_lossy(host.get());
    let path = String::from_utf8_lossy(path.get());
    let key = key.get();
    put(guard(None, || crate::proxy::capability(&host, &path, key)), out, capacity)
}

/// # Safety
/// `data` must point to `size` UTF-16 units, `out` to `capacity` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_link_secret_encode(
    data: *const u16,
    size: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let text = units(data, size);
    put(guard(None, || crate::proxy::encode_link_secret(text)), out, capacity)
}

/// # Safety
/// `data` must point to `size` UTF-16 units, `out` to `capacity` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_proxy_link_secret_decode(
    data: *const u16,
    size: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let text = units(data, size);
    put(guard(None, || crate::proxy::decode_link_secret(text)), out, capacity)
}

type TextSink = unsafe extern "C" fn(context: *mut c_void, index: i32, data: *const u8, size: usize);

/// # Safety
/// `key` must point to 256 bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_key_id(key: *const AuthKey) -> u64 {
    guard(0, || crate::mtproto::key_id(&*key))
}

/// # Safety
/// `key` must point to 256 bytes, `message` to 16, `aes_key` and `aes_iv` to
/// 32 writable bytes each.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_message_keys(
    old: u8,
    key: *const AuthKey,
    message: *const [u8; 16],
    send: u8,
    aes_key: *mut [u8; 32],
    aes_iv: *mut [u8; 32],
) {
    let make = if old != 0 {
        crate::mtproto::message_keys_old
    } else {
        crate::mtproto::message_keys
    };
    (*aes_key, *aes_iv) = make(&*key, &*message, send != 0);
}

/// # Safety
/// `source` must point to `size` readable bytes and `target` to `size`
/// writable ones, they may be the same. `key` and `iv` point to 32 bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_ige(
    encrypt: u8,
    source: *const u8,
    target: *mut u8,
    size: usize,
    key: *const [u8; 32],
    iv: *const [u8; 32],
) {
    if size == 0 {
        return;
    }
    std::ptr::copy(source, target, size);
    let data = std::slice::from_raw_parts_mut(target, size);
    if encrypt != 0 {
        crate::mtproto::ige_encrypt(data, &*key, &*iv);
    } else {
        crate::mtproto::ige_decrypt(data, &*key, &*iv);
    }
}

/// # Safety
/// `data` must point to `size` writable bytes, `key` to 32 bytes, `iv` and
/// `last` to 16 writable bytes each, `used` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_ctr(
    data: *mut u8,
    size: usize,
    key: *const [u8; 32],
    iv: *mut [u8; 16],
    used: *mut u32,
    last: *mut [u8; 16],
) {
    crate::mtproto::ctr(bytes_mut(data, size), &*key, &mut *iv, &mut *used, &mut *last);
}

/// # Safety
/// `data` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_packet_length(
    padded: u8,
    data: *const u8,
    size: usize,
) -> i32 {
    let data = text(data, size);
    let length = if padded != 0 {
        crate::mtproto::padded_length(data)
    } else {
        crate::mtproto::abridged_length(data)
    };
    match length {
        crate::mtproto::Length::Unknown => -1,
        crate::mtproto::Length::Invalid => -2,
        crate::mtproto::Length::Full(length) => length,
    }
}

/// # Safety
/// `header` must point to 4 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_abridged_header(count: u32, header: *mut [u8; 4]) -> i32 {
    let (bytes, size) = crate::mtproto::abridged_header(count);
    *header = bytes;
    size as i32
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every frame.
#[no_mangle]
pub unsafe extern "C" fn komaru_web_frames_parse(
    data: *const u8,
    size: usize,
    limit: usize,
    sink: unsafe extern "C" fn(
        context: *mut c_void,
        kind: u8,
        stream: u32,
        payload: *const u8,
        size: usize,
    ),
    context: *mut c_void,
) -> i64 {
    let data = text(data, size);
    let Some((frames, end)) = guard(None, || crate::mtproto::frames(data, limit)) else {
        return -1;
    };
    for frame in frames {
        let payload = &data[frame.payload];
        sink(context, frame.kind, frame.stream, payload.as_ptr(), payload.len());
    }
    end as i64
}

/// # Safety
/// `p` and `q` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_factorize(pq: u64, p: *mut u64, q: *mut u64) -> u8 {
    let Some((first, second)) = guard(None, || crate::mtproto::factorize(pq)) else {
        return 0;
    };
    *p = first;
    *q = second;
    1
}

#[repr(C)]
pub struct DcEndpoint {
    id: i32,
    flags: i32,
    port: i32,
    ip: Bytes,
    secret: Bytes,
}

impl DcEndpoint {
    fn of(from: &dc::Endpoint) -> DcEndpoint {
        DcEndpoint {
            id: from.id,
            flags: from.flags,
            port: from.port,
            ip: Bytes::of(&from.ip),
            secret: Bytes::of(&from.secret),
        }
    }

    unsafe fn get(&self) -> dc::Endpoint {
        dc::Endpoint {
            id: self.id,
            flags: self.flags,
            port: self.port,
            ip: self.ip.get().to_vec(),
            secret: self.secret.get().to_vec(),
        }
    }
}

#[repr(C)]
pub struct DcKey {
    id: i32,
    n: Bytes,
    e: Bytes,
}

type DcIdSink = unsafe extern "C" fn(context: *mut c_void, id: i32);
type DcKeySink = unsafe extern "C" fn(context: *mut c_void, key: *const DcKey);
type DcEndpointSink =
    unsafe extern "C" fn(context: *mut c_void, ipv6: u8, http: u8, endpoint: *const DcEndpoint);

unsafe fn list<'a, T>(data: *const T, count: usize) -> &'a [T] {
    if data.is_null() || count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(data, count)
    }
}

/// # Safety
/// `secret` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_secret_valid(secret: *const u8, size: usize) -> u8 {
    dc::valid_secret(text(secret, size)).into()
}

/// # Safety
/// `other` comes from this function or is null.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_new(other: *const DcOptions) -> *mut DcOptions {
    Box::into_raw(Box::new(other.as_ref().cloned().unwrap_or_default()))
}

/// # Safety
/// `options` comes from komaru_dc_options_new and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_free(options: *mut DcOptions) {
    if !options.is_null() {
        guard((), || drop(Box::from_raw(options)));
    }
}

/// # Safety
/// `options` comes from komaru_dc_options_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_built_in(options: *mut DcOptions, test: u8) {
    guard((), || *options = DcOptions::built_in(test != 0))
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `endpoint` is valid.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_add(options: *mut DcOptions, endpoint: *const DcEndpoint) {
    guard((), || {
        (*options).add((*endpoint).get());
    })
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `endpoints` points to `count`
/// of them, `sink` is called with `context` for every changed id.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_update(
    options: *mut DcOptions,
    endpoints: *const DcEndpoint,
    count: usize,
    overwrite: u8,
    sink: DcIdSink,
    context: *mut c_void,
) {
    let endpoints = list(endpoints, count);
    let changed = guard(vec![], || {
        (*options).update(endpoints.iter().map(|one| one.get()).collect(), overwrite != 0)
    });
    changed.into_iter().for_each(|id| sink(context, id));
}

/// # Safety
/// `options` and `other` come from komaru_dc_options_new and are not the
/// same, `sink` is called with `context` for every changed id.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_merge(
    options: *mut DcOptions,
    other: *mut DcOptions,
    sink: DcIdSink,
    context: *mut c_void,
) {
    let changed = guard(vec![], || (*options).merge(&mut *other));
    changed.into_iter().for_each(|id| sink(context, id));
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `keys` points to `count` of
/// them, `sink` is called with `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_serialize(
    options: *const DcOptions,
    keys: *const DcKey,
    count: usize,
    sink: TextSink,
    context: *mut c_void,
) {
    let keys = list(keys, count);
    let data = guard(vec![], || {
        let keys: Vec<_> =
            keys.iter().map(|key| dc::Key { id: key.id, n: key.n.get(), e: key.e.get() }).collect();
        (*options).serialize(&keys)
    });
    sink(context, 0, data.as_ptr(), data.len());
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `data` points to `size` bytes,
/// `sink` is called with `context` for every key.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_read(
    options: *mut DcOptions,
    data: *const u8,
    size: usize,
    sink: DcKeySink,
    context: *mut c_void,
) -> u8 {
    let data = text(data, size);
    let Some(keys) = guard(None, || (*options).read(data)) else {
        return 0;
    };
    for key in keys {
        sink(context, &DcKey { id: key.id, n: Bytes::of(key.n), e: Bytes::of(key.e) });
    }
    1
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `sink` is called with
/// `context` for every id.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_config_ids(
    options: *const DcOptions,
    sink: DcIdSink,
    context: *mut c_void,
) {
    let ids = guard(vec![], || (*options).config_ids());
    ids.into_iter().for_each(|id| sink(context, id));
}

/// # Safety
/// `options` comes from komaru_dc_options_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_type(options: *const DcOptions, shifted: i32) -> i32 {
    guard(0, || match (*options).kind(shifted) {
        dc::Kind::Regular => 0,
        dc::Kind::Temporary => 1,
        dc::Kind::MediaCluster => 2,
        dc::Kind::Cdn => 3,
    })
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `sink` is called with
/// `context` for every address.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_lookup(
    options: *const DcOptions,
    id: i32,
    kind: i32,
    through_proxy: u8,
    sink: DcEndpointSink,
    context: *mut c_void,
) {
    let kind = match kind {
        1 => dc::Kind::Temporary,
        2 => dc::Kind::MediaCluster,
        3 => dc::Kind::Cdn,
        _ => dc::Kind::Regular,
    };
    let found = guard(Default::default(), || (*options).lookup(id, kind, through_proxy != 0));
    for (ipv6, lists) in (0..).zip(&found) {
        for (http, list) in (0..).zip(lists) {
            for endpoint in list {
                sink(context, ipv6, http, &DcEndpoint::of(endpoint));
            }
        }
    }
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `sink` is called with
/// `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_text(
    options: *const DcOptions,
    sink: TextSink,
    context: *mut c_void,
) {
    send(guard(None, || Some((*options).to_text())), sink, context);
}

/// # Safety
/// `options` comes from komaru_dc_options_new, `data` points to `size` bytes,
/// `changed` is called with `context` for every changed id and `error` with
/// the wrong line.
#[no_mangle]
pub unsafe extern "C" fn komaru_dc_options_read_text(
    options: *mut DcOptions,
    data: *const u8,
    size: usize,
    changed: DcIdSink,
    error: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = String::from_utf8_lossy(text(data, size));
    let ids = guard(Err(""), || {
        dc::parse_text(&data).map(|endpoints| (*options).update(endpoints, true))
    });
    match ids {
        Ok(ids) => {
            ids.into_iter().for_each(|id| changed(context, id));
            1
        }
        Err(line) => {
            error(context, 0, line.as_ptr(), line.len());
            0
        }
    }
}

type RandomSource = unsafe extern "C" fn(data: *mut u8, size: usize);

/// # Safety
/// `secret` must point to `size` bytes, `keys` to 96, `random` fills the
/// bytes it is given, `sink` is called with `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_tls_new(
    secret: *const u8,
    size: usize,
    keys: *const [crate::tls::PublicKey; 3],
    now: i32,
    random: RandomSource,
    sink: TextSink,
    context: *mut c_void,
) -> *mut TlsStream {
    let secret = text(secret, size);
    let mut random = |bytes: &mut [u8]| random(bytes.as_mut_ptr(), bytes.len());
    let made = guard(None, || TlsStream::new(secret, &*keys, now, &mut random));
    let Some((stream, hello)) = made else {
        return std::ptr::null_mut();
    };
    sink(context, 0, hello.as_ptr(), hello.len());
    Box::into_raw(Box::new(stream))
}

/// # Safety
/// `stream` comes from komaru_tls_new and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn komaru_tls_free(stream: *mut TlsStream) {
    if !stream.is_null() {
        guard((), || drop(Box::from_raw(stream)));
    }
}

const TLS_PANIC: &std::ffi::CStr = c"Internal error.";

/// # Safety
/// `stream` comes from komaru_tls_new, `data` points to `size` bytes, `error`
/// is writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_tls_feed(
    stream: *mut TlsStream,
    data: *const u8,
    size: usize,
    error: *mut *const std::ffi::c_char,
) -> i32 {
    let data = text(data, size);
    match guard(Err(TLS_PANIC), || (*stream).feed(data)) {
        Ok(crate::tls::Fed::Waiting) => 0,
        Ok(crate::tls::Fed::Connected) => 1,
        Ok(crate::tls::Fed::Ready) => 2,
        Err(text) => {
            *error = text.as_ptr();
            -1
        }
    }
}

/// # Safety
/// `stream` comes from komaru_tls_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_tls_has_data(stream: *const TlsStream) -> u8 {
    (*stream).has_data().into()
}

/// # Safety
/// `stream` comes from komaru_tls_new, `data` points to `size` writable
/// bytes, `error` is writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_tls_read(
    stream: *mut TlsStream,
    data: *mut u8,
    size: usize,
    error: *mut *const std::ffi::c_char,
) -> usize {
    let data = bytes_mut(data, size);
    let (read, status) = guard((0, Err(TLS_PANIC)), || (*stream).read(data));
    if let Err(text) = status {
        *error = text.as_ptr();
    }
    read
}

/// # Safety
/// `prefix` and `data` point to that many bytes, `sink` is called with
/// `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_tls_records(
    prefix: *const u8,
    prefix_size: usize,
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) {
    let (prefix, data) = (text(prefix, prefix_size), text(data, size));
    let result = guard(vec![], || crate::tls::records(prefix, data));
    sink(context, 0, result.as_ptr(), result.len());
}

/// # Safety
/// `data` must point to `size` bytes and `signature` to 16 writable ones.
#[no_mangle]
pub unsafe extern "C" fn komaru_tdf_signature(
    data: *const u8,
    size: usize,
    version: i32,
    signature: *mut [u8; 16],
) {
    *signature = crate::tdf::signature(text(data, size), version);
}

/// # Safety
/// `data` must point to `size` bytes, `version`, `offset` and `length` must
/// be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_tdf_open(
    data: *const u8,
    size: usize,
    max_version: i32,
    version: *mut i32,
    offset: *mut usize,
    length: *mut usize,
) -> i32 {
    use crate::tdf::FileError;
    match crate::tdf::open(text(data, size), max_version) {
        Ok((found, range)) => {
            *version = found;
            *offset = range.start;
            *length = range.len();
            0
        }
        Err(FileError::Magic) => 1,
        Err(FileError::Version) => 2,
        Err(FileError::Size) => 3,
        Err(FileError::Signature) => 4,
    }
}

/// # Safety
/// `target` must point to `size` writable bytes, `key` to 256 bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_tdf_encrypt(
    target: *mut u8,
    size: usize,
    data_size: u32,
    key: *const AuthKey,
) -> u8 {
    crate::tdf::encrypt(bytes_mut(target, size), data_size, &*key).into()
}

/// # Safety
/// `data` must point to `size` writable bytes, `key` to 256 bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_tdf_decrypt(
    data: *mut u8,
    size: usize,
    key: *const AuthKey,
) -> i64 {
    use crate::tdf::DecryptError;
    match crate::tdf::decrypt(bytes_mut(data, size), &*key) {
        Ok(size) => size.into(),
        Err(DecryptError::Size) => -1,
        Err(DecryptError::Key) => -2,
        Err(DecryptError::Length) => -3,
    }
}

#[repr(C)]
pub struct MtpMessage {
    salt: u64,
    id: u64,
    seq: u32,
    size: u32,
}

/// # Safety
/// `key` must point to 256 bytes, `data` to `size` bytes and `result` to 16
/// writable ones.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_message_key(
    key: *const AuthKey,
    data: *const u8,
    size: usize,
    send: u8,
    result: *mut [u8; 16],
) {
    *result = session::message_key(&*key, text(data, size), send != 0);
}

/// # Safety
/// `packet` must point to `size` bytes, `key` to 256 bytes, `target` to
/// `target_size` writable ones, `message` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_open(
    packet: *const u8,
    size: usize,
    key: *const AuthKey,
    key_id: u64,
    session: u64,
    target: *mut u8,
    target_size: usize,
    message: *mut MtpMessage,
) -> i32 {
    use session::OpenError;
    let (packet, target) = (text(packet, size), bytes_mut(target, target_size));
    match session::open(packet, &*key, key_id, session, target) {
        Ok(opened) => {
            *message = MtpMessage {
                salt: opened.salt,
                id: opened.id,
                seq: opened.seq,
                size: opened.length,
            };
            0
        }
        Err(OpenError::Size) => 1,
        Err(OpenError::KeyId) => 2,
        Err(OpenError::Hash) => 3,
        Err(OpenError::Length) => 4,
        Err(OpenError::Session) => 5,
        Err(OpenError::Id) => 6,
    }
}

/// # Safety
/// `data` must point to `size` bytes, `message` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_container_next(
    data: *const u8,
    size: usize,
    message: *mut MtpMessage,
) -> i32 {
    use session::PartError;
    match session::next_part(text(data, size)) {
        Ok(part) => {
            *message = MtpMessage { salt: 0, id: part.id, seq: part.seq, size: part.length };
            0
        }
        Err(PartError::Parse) => 1,
        Err(PartError::Id) => 2,
        Err(PartError::Length) => 3,
    }
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` once
/// when the result is 0.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_unpack(
    data: *const u8,
    size: usize,
    limit: usize,
    sink: TextSink,
    context: *mut c_void,
) -> i32 {
    use session::UnpackError;
    let data = text(data, size);
    match guard(Err(UnpackError::Data), || session::unpack(data, limit)) {
        Ok(result) => {
            sink(context, 0, result.as_ptr(), result.len());
            0
        }
        Err(UnpackError::Parse) => 1,
        Err(UnpackError::Limit) => 2,
        Err(UnpackError::Data) => 3,
        Err(UnpackError::Length) => 4,
    }
}

#[no_mangle]
pub extern "C" fn komaru_received_ids_new() -> *mut ReceivedIds {
    Box::into_raw(Box::default())
}

/// # Safety
/// `ids` comes from komaru_received_ids_new and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn komaru_received_ids_free(ids: *mut ReceivedIds) {
    if !ids.is_null() {
        drop(Box::from_raw(ids));
    }
}

/// # Safety
/// `ids` comes from komaru_received_ids_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_received_ids_register(
    ids: *mut ReceivedIds,
    id: u64,
    need_ack: u8,
) -> i32 {
    match (*ids).register(id, need_ack != 0) {
        session::Registered::Success => 0,
        session::Registered::Duplicate => 1,
        session::Registered::TooOld => 2,
    }
}

/// # Safety
/// `ids` comes from komaru_received_ids_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_received_ids_lookup(ids: *const ReceivedIds, id: u64) -> i32 {
    match (*ids).lookup(id) {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}

/// # Safety
/// `ids` comes from komaru_received_ids_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_received_ids_shrink(ids: *mut ReceivedIds) {
    (*ids).shrink();
}

/// # Safety
/// `ids` comes from komaru_received_ids_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_received_ids_clear(ids: *mut ReceivedIds) {
    (*ids).clear();
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every record.
#[no_mangle]
pub unsafe extern "C" fn komaru_dns_parse(
    data: *const u8,
    size: usize,
    sink: unsafe extern "C" fn(context: *mut c_void, data: Bytes, ttl: i64),
    context: *mut c_void,
) {
    let data = text(data, size);
    for answer in guard(vec![], || config::dns(data, None)) {
        sink(context, Bytes::of(answer.data.as_bytes()), answer.ttl);
    }
}

/// # Safety
/// `data` must point to `size` bytes and `result` to 256 writable ones.
#[no_mangle]
pub unsafe extern "C" fn komaru_config_extract(
    source: i32,
    data: *const u8,
    size: usize,
    result: *mut [u8; 256],
) -> u8 {
    let source = match source {
        0 => config::Source::Dns,
        1 => config::Source::Remote,
        2 => config::Source::Realtime,
        3 => config::Source::FireStore,
        _ => return 0,
    };
    let data = text(data, size);
    let Some(found) = guard(None, || config::extract(source, data)) else {
        return 0;
    };
    *result = found;
    1
}

/// # Safety
/// `config` must point to 256 bytes, `phone` to `phone_size` bytes, `sink` is
/// called with `context` for every address.
#[no_mangle]
pub unsafe extern "C" fn komaru_config_open(
    config: *const [u8; 256],
    now: i32,
    phone: *const u8,
    phone_size: usize,
    sink: unsafe extern "C" fn(context: *mut c_void, endpoint: *const DcEndpoint),
    context: *mut c_void,
) -> u8 {
    let phone = String::from_utf8_lossy(text(phone, phone_size));
    let Some(found) = guard(None, || config::open(&*config, now, &phone)) else {
        return 0;
    };
    for address in found {
        let endpoint = DcEndpoint {
            id: address.dc,
            flags: 0,
            port: address.port,
            ip: Bytes::of(address.ip.as_bytes()),
            secret: Bytes::of(&address.secret),
        };
        sink(context, &endpoint);
    }
    1
}

/// # Safety
/// `date` must point to `size` bytes, `result` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_http_date(date: *const u8, size: usize, result: *mut i64) -> u8 {
    let date = String::from_utf8_lossy(text(date, size));
    let Some(time) = guard(None, || config::http_date(&date)) else {
        return 0;
    };
    *result = time;
    1
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for the
/// type and then for the description when the result is 1.
#[no_mangle]
pub unsafe extern "C" fn komaru_rpc_error(
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = String::from_utf8_lossy(text(data, size));
    let Some((kind, description)) = guard(None, || config::rpc_error(&data)) else {
        return 0;
    };
    sink(context, 0, kind.as_ptr(), kind.len());
    sink(context, 1, description.as_ptr(), description.len());
    1
}

#[repr(C)]
pub struct CtrState {
    key: [u8; 32],
    iv: [u8; 16],
}

/// # Safety
/// `header` must point to 64 writable bytes, `secret` to 16 bytes or be null,
/// `send` and `receive` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_obfuscate(
    header: *mut [u8; crate::ws::HEADER],
    protocol: u32,
    dc: i16,
    secret: *const [u8; 16],
    send: *mut CtrState,
    receive: *mut CtrState,
) -> u8 {
    let Some(states) = handshake::obfuscate(&mut *header, protocol, dc, secret.as_ref()) else {
        return 0;
    };
    let [first, second] = states.map(|state| CtrState { key: state.key, iv: state.iv });
    *send = first;
    *receive = second;
    1
}

/// # Safety
/// `data` must point to 192 bytes, `key` to 32 and `result` to 256 writable
/// ones.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_wrap_inner(
    data: *const [u8; 192],
    key: *const [u8; 32],
    result: *mut [u8; 256],
) {
    *result = handshake::wrap_inner(&*data, &*key);
}

/// # Safety
/// `new_nonce` must point to 32 bytes, `server_nonce` to 16, `key` and `iv`
/// to 32 writable bytes each.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_answer_keys(
    new_nonce: *const [u8; 32],
    server_nonce: *const [u8; 16],
    key: *mut [u8; 32],
    iv: *mut [u8; 32],
) {
    (*key, *iv) = handshake::answer_keys(&*new_nonce, &*server_nonce);
}

/// # Safety
/// `buffer` must point to `size` writable bytes, `key` and `iv` to 32 bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_seal_answer(
    buffer: *mut u8,
    size: usize,
    data_size: usize,
    key: *const [u8; 32],
    iv: *const [u8; 32],
) -> u8 {
    handshake::seal_answer(bytes_mut(buffer, size), data_size, &*key, &*iv).into()
}

/// # Safety
/// `buffer` must point to `size` writable bytes, `key` to 256 bytes and
/// `message` to 16 writable ones.
#[no_mangle]
pub unsafe extern "C" fn komaru_mtp_seal_old(
    buffer: *mut u8,
    size: usize,
    data_size: usize,
    key: *const AuthKey,
    message: *mut [u8; 16],
) -> u8 {
    let Some(result) = handshake::seal_old(bytes_mut(buffer, size), data_size, &*key) else {
        return 0;
    };
    *message = result;
    1
}

/// # Safety
/// `data` must point to `size` bytes and `key` to `key_size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_websocket_upgrade(
    data: *const u8,
    size: usize,
    key: *const u8,
    key_size: usize,
) -> i64 {
    match websocket::upgrade(text(data, size), text(key, key_size)) {
        websocket::Step::More => 0,
        websocket::Step::Bad => -1,
        websocket::Step::Done(size) => size as i64,
    }
}

/// # Safety
/// `data` must point to `size` writable bytes, `opcode`, `offset` and
/// `length` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_websocket_next(
    data: *mut u8,
    size: usize,
    opcode: *mut u8,
    offset: *mut usize,
    length: *mut usize,
) -> i32 {
    match websocket::next(bytes_mut(data, size)) {
        websocket::Step::More => 0,
        websocket::Step::Bad => -1,
        websocket::Step::Done(frame) => {
            *opcode = frame.opcode;
            *offset = frame.start;
            *length = frame.size;
            1
        }
    }
}

/// # Safety
/// `data` must point to `size` bytes and `mask` to 4, `sink` is called with
/// `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_websocket_frame(
    data: *const u8,
    size: usize,
    opcode: u8,
    mask: *const [u8; 4],
    sink: TextSink,
    context: *mut c_void,
) {
    let frame = websocket::frame(text(data, size), opcode, &*mask);
    sink(context, 0, frame.as_ptr(), frame.len());
}

unsafe fn send(value: Option<String>, sink: TextSink, context: *mut c_void) -> u8 {
    let Some(value) = value else {
        return 0;
    };
    sink(context, 0, value.as_ptr(), value.len());
    1
}

#[repr(C)]
pub struct ImportCounts {
    new_filters: i32,
    removed_filters: i32,
    updated_filters: i32,
    new_exclusions: i32,
    removed_exclusions: i32,
}

/// # Safety
/// `data` must point to `size` bytes, `counts` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_import_new(
    data: *const u8,
    size: usize,
    counts: *mut ImportCounts,
) -> *mut Changes {
    let data = text(data, size);
    let Some(changes) = guard(None, || crate::backup::read(data)) else {
        return std::ptr::null_mut();
    };
    *counts = ImportCounts {
        new_filters: changes.new_filters.len() as i32,
        removed_filters: changes.removed_filters.len() as i32,
        updated_filters: changes.updated_filters.len() as i32,
        new_exclusions: changes.new_exclusions.len() as i32,
        removed_exclusions: changes.removed_exclusions.len() as i32,
    };
    Box::into_raw(Box::new(changes))
}

type PeerSink = unsafe extern "C" fn(
    context: *mut c_void,
    has_dialog_id: u8,
    dialog_id: i64,
    hint: *const u8,
    size: usize,
);

/// # Safety
/// `changes` comes from komaru_filter_import_new, `sink` is called with
/// `context` for every peer.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_import_peers(
    changes: *const Changes,
    sink: PeerSink,
    context: *mut c_void,
) {
    for peer in &(*changes).peers {
        sink(
            context,
            peer.dialog_id.is_some().into(),
            peer.dialog_id.unwrap_or(0),
            peer.hint.as_ptr(),
            peer.hint.len(),
        );
    }
}

/// # Safety
/// `changes` comes from komaru_filter_import_new.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_import_apply(changes: *const Changes) {
    guard((), || (*changes).apply())
}

/// # Safety
/// `changes` comes from komaru_filter_import_new and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn komaru_filter_import_free(changes: *mut Changes) {
    if !changes.is_null() {
        drop(Box::from_raw(changes));
    }
}

#[repr(C)]
pub struct DialogName {
    dialog_id: i64,
    name: Bytes,
}

/// # Safety
/// `peers` must point to `count` rows, `sink` is called with `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_filters_export(
    peers: *const DialogName,
    count: usize,
    sink: TextSink,
    context: *mut c_void,
) {
    let peers = if peers.is_null() || count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(peers, count)
    };
    let peers: Vec<_> = peers
        .iter()
        .map(|peer| (peer.dialog_id, String::from_utf8_lossy(peer.name.get()).into_owned()))
        .collect();
    send(guard(None, || Some(crate::backup::export(&peers))), sink, context);
}

#[repr(C)]
pub struct Badge {
    id: u64,
    face: u32,
    particles: u32,
    face_theme: u8,
    particles_theme: u8,
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every badge.
#[no_mangle]
pub unsafe extern "C" fn komaru_badges_parse(
    data: *const u8,
    size: usize,
    sink: unsafe extern "C" fn(context: *mut c_void, badge: *const Badge),
    context: *mut c_void,
) {
    let data = text(data, size);
    for badge in guard(Vec::new(), || crate::lists::badges(data)) {
        let argb = |rgb: u32| (u32::from(badge.alpha) << 24) | rgb;
        let row = Badge {
            id: badge.id,
            face: argb(badge.face.rgb),
            particles: argb(badge.particles.rgb),
            face_theme: badge.face.theme.into(),
            particles_theme: badge.particles.theme.into(),
        };
        sink(context, &row);
    }
}

#[repr(C)]
pub struct StatusRef {
    set: Bytes,
    index: i32,
    id: u64,
    random: u8,
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every line.
#[no_mangle]
pub unsafe extern "C" fn komaru_statuses_parse(
    data: *const u8,
    size: usize,
    limit: usize,
    sink: unsafe extern "C" fn(
        context: *mut c_void,
        id: u64,
        period: i64,
        text: *const u8,
        size: usize,
        refs: *const StatusRef,
        count: usize,
    ),
    context: *mut c_void,
) {
    let data = text(data, size);
    for line in guard(Vec::new(), || crate::lists::statuses(data, limit)) {
        let refs: Vec<_> = line
            .refs
            .iter()
            .map(|status| StatusRef {
                set: Bytes::of(status.set.as_bytes()),
                index: status.index,
                id: status.id,
                random: status.random.into(),
            })
            .collect();
        let text = &line.text;
        sink(context, line.id, line.period, text.as_ptr(), text.len(), refs.as_ptr(), refs.len());
    }
}

#[repr(C)]
pub struct BadgeMapSinks {
    id: unsafe extern "C" fn(context: *mut c_void, kind: i32, id: i64),
    badge: unsafe extern "C" fn(
        context: *mut c_void,
        id: i64,
        document_id: i64,
        text: *const u8,
        size: usize,
    ),
    donate: TextSink,
}

/// # Safety
/// `data` must point to `size` bytes, the sinks are called with `context`.
#[no_mangle]
pub unsafe extern "C" fn komaru_badge_map_parse(
    data: *const u8,
    size: usize,
    sinks: *const BadgeMapSinks,
    context: *mut c_void,
) -> u8 {
    let data = text(data, size);
    let sinks = &*sinks;
    let Some(map) = guard(None, || crate::lists::map(data)) else {
        return 0;
    };
    for (kind, ids) in map.ids.iter().enumerate() {
        for &id in ids {
            (sinks.id)(context, kind as i32, id);
        }
    }
    for badge in &map.badges {
        let text = &badge.text;
        (sinks.badge)(context, badge.id, badge.document_id, text.as_ptr(), text.len());
    }
    for (index, value) in map.donate.iter().enumerate().filter(|(_, value)| !value.is_empty()) {
        (sinks.donate)(context, index as i32, value.as_ptr(), value.len());
    }
    1
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every field.
#[no_mangle]
pub unsafe extern "C" fn komaru_now_playing_parse(
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) {
    let data = text(data, size);
    let fields = guard(None, || crate::feeds::now_playing(data));
    for (index, value) in fields.iter().flatten().enumerate() {
        sink(context, index as i32, value.as_ptr(), value.len());
    }
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` at most once.
#[no_mangle]
pub unsafe extern "C" fn komaru_artwork_find(
    data: Bytes,
    title: Bytes,
    artist: Bytes,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let title = String::from_utf8_lossy(title.get());
    let artist = String::from_utf8_lossy(artist.get());
    let data = data.get();
    send(guard(None, || crate::feeds::artwork(data, &title, &artist)), sink, context)
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every field when a track plays, `duration` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_track_parse(
    service: i32,
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
    duration: *mut i32,
) -> i32 {
    use crate::music::Playing;

    let data = text(data, size);
    let playing = guard(Playing::Failed, || match service {
        0 => crate::music::last_fm(data),
        _ => crate::music::stats_fm(data),
    });
    let track = match &playing {
        Playing::Failed => return 0,
        Playing::Nothing => return 1,
        Playing::Track(track) => track,
    };
    let fields =
        [&track.title, &track.artist, &track.album, track.platform, &track.url, &track.cover];
    for (index, value) in fields.into_iter().enumerate() {
        sink(context, index as i32, value.as_ptr(), value.len());
    }
    *duration = track.duration;
    2
}

/// # Safety
/// `data` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_lastfm_duration(data: *const u8, size: usize) -> i32 {
    let data = text(data, size);
    guard(0, || crate::music::last_fm_duration(data))
}

/// # Safety
/// The strings must be readable.
#[no_mangle]
pub unsafe extern "C" fn komaru_song_matches(
    title: Bytes,
    performer: Bytes,
    wanted_title: Bytes,
    wanted_artist: Bytes,
    loose: u8,
) -> u8 {
    let [title, performer, wanted_title, wanted_artist] =
        [&title, &performer, &wanted_title, &wanted_artist]
            .map(|bytes| String::from_utf8_lossy(bytes.get()));
    guard(0, || {
        let song = (&*title, &*performer);
        u8::from(crate::music::matches(song, (&wanted_title, &wanted_artist), loose != 0))
    })
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_now_playing_bio(
    artist: Bytes,
    title: Bytes,
    about: Bytes,
    limit: usize,
    sink: TextSink,
    context: *mut c_void,
) {
    let [artist, title, about] =
        [&artist, &title, &about].map(|bytes| String::from_utf8_lossy(bytes.get()));
    let bio = guard(None, || Some(crate::music::bio(&artist, &title, &about, limit)));
    send(bio, sink, context);
}

/// # Safety
/// `data` must be readable, `sink` is called with `context` at most once.
#[no_mangle]
pub unsafe extern "C" fn komaru_bio_backup_find(
    data: Bytes,
    user_id: u64,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = data.get();
    send(guard(None, || crate::music::find_backup(data, user_id)), sink, context)
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` at most once.
#[no_mangle]
pub unsafe extern "C" fn komaru_bio_backup_update(
    data: Bytes,
    user_id: u64,
    bio: Bytes,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = data.get();
    let bio = String::from_utf8_lossy(bio.get());
    send(guard(None, || crate::music::update_backup(data, user_id, &bio)), sink, context)
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` at most once.
#[no_mangle]
pub unsafe extern "C" fn komaru_cover_find(
    data: Bytes,
    performer: Bytes,
    title: Bytes,
    large: u8,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = data.get();
    let performer = String::from_utf8_lossy(performer.get());
    let title = String::from_utf8_lossy(title.get());
    send(guard(None, || crate::music::cover(data, &performer, &title, large != 0)), sink, context)
}

/// # Safety
/// `data` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_permissions_read(data: *const u8, size: usize) {
    let data = text(data, size);
    guard((), || crate::permissions::read(data))
}

/// # Safety
/// The strings must be readable.
#[no_mangle]
pub unsafe extern "C" fn komaru_permission_get(plugin: Bytes, action: Bytes) -> i32 {
    let plugin = String::from_utf8_lossy(plugin.get());
    let action = String::from_utf8_lossy(action.get());
    guard(None, || crate::permissions::get(&plugin, &action)).map_or(-1, i32::from)
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_permission_set(
    plugin: Bytes,
    action: Bytes,
    allowed: u8,
    sink: TextSink,
    context: *mut c_void,
) {
    let plugin = String::from_utf8_lossy(plugin.get());
    let action = String::from_utf8_lossy(action.get());
    let file = guard(None, || Some(crate::permissions::set(&plugin, &action, allowed != 0)));
    send(file, sink, context);
}

/// # Safety
/// The strings must be readable.
#[no_mangle]
pub unsafe extern "C" fn komaru_permission_allow_once(plugin: Bytes, action: Bytes) {
    let plugin = String::from_utf8_lossy(plugin.get());
    let action = String::from_utf8_lossy(action.get());
    guard((), || crate::permissions::allow_once(&plugin, &action))
}

/// # Safety
/// `plugin` must be readable, `sink` is called with `context` at most once.
#[no_mangle]
pub unsafe extern "C" fn komaru_permissions_forget(
    plugin: Bytes,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let plugin = String::from_utf8_lossy(plugin.get());
    send(guard(None, || crate::permissions::forget(&plugin)), sink, context)
}

type PriceSink = unsafe extern "C" fn(
    context: *mut c_void,
    code: *const u8,
    size: usize,
    price: f64,
    live: u8,
);

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every currency.
#[no_mangle]
pub unsafe extern "C" fn komaru_prices_parse(
    data: *const u8,
    size: usize,
    coins: u8,
    sink: PriceSink,
    context: *mut c_void,
) {
    let data = text(data, size);
    if coins != 0 {
        for (code, price) in guard(Vec::new(), || crate::feeds::coins(data)) {
            sink(context, code.as_ptr(), code.len(), price, 1);
        }
    } else {
        for (code, price, live) in guard(Vec::new(), || crate::feeds::currencies(data)) {
            sink(context, code.as_ptr(), code.len(), price, live.into());
        }
    }
}

/// # Safety
/// `data` must point to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_gram_price(source: i32, data: *const u8, size: usize) -> f64 {
    let data = text(data, size);
    guard(None, || crate::feeds::gram(source, data)).unwrap_or(0.0)
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` once.
#[no_mangle]
pub unsafe extern "C" fn komaru_google_request(
    value: Bytes,
    from: Bytes,
    to: Bytes,
    sink: TextSink,
    context: *mut c_void,
) {
    let [value, from, to] =
        [&value, &from, &to].map(|bytes| String::from_utf8_lossy(bytes.get()));
    send(guard(None, || Some(crate::feeds::google_request(&value, &from, &to))), sink, context);
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` at most
/// once.
#[no_mangle]
pub unsafe extern "C" fn komaru_google_parse(
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = text(data, size);
    send(guard(None, || crate::feeds::google(data)), sink, context)
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` at most
/// once.
#[no_mangle]
pub unsafe extern "C" fn komaru_yandex_parse(
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let data = text(data, size);
    send(guard(None, || crate::feeds::yandex(data)), sink, context)
}

/// # Safety
/// `data` must point to `size` UTF-16 units, `sink` is called with `context`
/// for every range.
#[no_mangle]
pub unsafe extern "C" fn komaru_zalgo_find(
    data: *const u16,
    size: usize,
    sink: RangeSink,
    context: *mut c_void,
) {
    let value = units(data, size);
    for (offset, length) in guard(Vec::new(), || crate::text::zalgo(value)) {
        sink(context, offset as i64, length as i64);
    }
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` at most
/// once.
#[no_mangle]
pub unsafe extern "C" fn komaru_preview_host(
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) -> u8 {
    let host = String::from_utf8_lossy(text(data, size));
    send(guard(None, || crate::text::preview_host(&host)), sink, context)
}

/// # Safety
/// The strings must be readable, `sink` is called with `context` for every host.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_hosts(
    dc: i32,
    media: u8,
    prefix: Bytes,
    media_suffix: Bytes,
    domain: Bytes,
    preferred: Bytes,
    sink: TextSink,
    context: *mut c_void,
) {
    let [prefix, media_suffix, domain, preferred] = [&prefix, &media_suffix, &domain, &preferred]
        .map(|bytes| String::from_utf8_lossy(bytes.get()));
    let hosts = guard(Vec::new(), || {
        crate::ws::hosts(dc, media != 0, &prefix, &media_suffix, &domain, &preferred)
    });
    for (index, host) in hosts.iter().enumerate() {
        sink(context, index as i32, host.as_ptr(), host.len());
    }
}

/// # Safety
/// `data` must point to `size` bytes, `sink` is called with `context` for
/// every part that was found.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_endpoint(
    data: *const u8,
    size: usize,
    sink: TextSink,
    context: *mut c_void,
) {
    let source = String::from_utf8_lossy(text(data, size));
    let found = guard(Default::default(), || crate::ws::endpoint(&source));
    let (prefix, domain) = found.server.unzip();
    for (index, value) in [found.path, prefix, domain].into_iter().enumerate() {
        if let Some(value) = value {
            sink(context, index as i32, value.as_ptr(), value.len());
        }
    }
}

/// # Safety
/// `secret` must point to 16 bytes and `header` to 64.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_new(
    secret: *const [u8; 16],
    header: *const [u8; crate::ws::HEADER],
) -> *mut WsSession {
    guard(std::ptr::null_mut(), || {
        Box::into_raw(Box::new(WsSession::accept(&*secret, &*header)))
    })
}

/// # Safety
/// `session` comes from komaru_ws_session_new, `media` must be writable.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_dc(session: *const WsSession, media: *mut u8) -> i32 {
    *media = u8::from((*session).media());
    (*session).dc()
}

/// # Safety
/// `session` comes from komaru_ws_session_new, `random` and `header` point to
/// 64 bytes each.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_connect(
    session: *mut WsSession,
    random: *const [u8; crate::ws::HEADER],
    header: *mut [u8; crate::ws::HEADER],
) -> u8 {
    let Some(result) = guard(None, || (*session).connect(&*random)) else {
        return 0;
    };
    *header = result;
    1
}

unsafe fn bytes_mut<'a>(data: *mut u8, size: usize) -> &'a mut [u8] {
    if data.is_null() || size == 0 {
        &mut []
    } else {
        std::slice::from_raw_parts_mut(data, size)
    }
}

/// # Safety
/// `session` comes from komaru_ws_session_new, `data` points to `size`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_from_client(
    session: *mut WsSession,
    data: *mut u8,
    size: usize,
) -> u8 {
    guard(0, || {
        (*session).from_client(bytes_mut(data, size));
        1
    })
}

/// # Safety
/// `session` comes from komaru_ws_session_new, `data` points to `size`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_to_upstream(
    session: *mut WsSession,
    data: *mut u8,
    size: usize,
) -> u8 {
    guard(0, || u8::from((*session).to_upstream(bytes_mut(data, size))))
}

/// # Safety
/// `session` comes from komaru_ws_session_new, `data` points to `size`
/// writable bytes.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_to_client(
    session: *mut WsSession,
    data: *mut u8,
    size: usize,
) -> u8 {
    guard(0, || u8::from((*session).to_client(bytes_mut(data, size))))
}

/// # Safety
/// `session` comes from komaru_ws_session_new and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn komaru_ws_session_free(session: *mut WsSession) {
    if !session.is_null() {
        guard((), || drop(Box::from_raw(session)));
    }
}

#[no_mangle]
pub extern "C" fn komaru_core_abi_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn komaru_core_version() -> u32 {
    2
}

#[no_mangle]
pub extern "C" fn komaru_pack_owner_id(id: u64) -> u64 {
    crate::packs::owner_id(id)
}

#[no_mangle]
pub extern "C" fn komaru_hw_budget_acquire(key: usize, width: u32, height: u32) -> u8 {
    guard(0, || u8::from(crate::media_budget::acquire(key, width, height)))
}

#[no_mangle]
pub extern "C" fn komaru_hw_budget_release(key: usize) {
    guard((), || crate::media_budget::release(key))
}

#[no_mangle]
pub extern "C" fn komaru_hw_budget_used_bytes() -> u64 {
    guard(0, crate::media_budget::used_bytes)
}

#[no_mangle]
pub extern "C" fn komaru_hw_budget_active_count() -> u32 {
    guard(0, crate::media_budget::active_count)
}

#[no_mangle]
pub extern "C" fn komaru_hw_decoder_new() -> *mut HardwareDecoder {
    guard(std::ptr::null_mut(), || {
        Box::into_raw(Box::new(HardwareDecoder::default()))
    })
}

#[no_mangle]
pub unsafe extern "C" fn komaru_hw_decoder_device(
    decoder: *mut HardwareDecoder,
    backend: std::ffi::c_int,
    width: u32,
    height: u32,
    callbacks: *const DeviceCallbacks,
) -> *mut c_void {
    guard(std::ptr::null_mut(), || {
        (*decoder).device(backend, width, height, &*callbacks)
    })
}

#[no_mangle]
pub unsafe extern "C" fn komaru_hw_decoder_reset(decoder: *mut HardwareDecoder) {
    guard((), || (*decoder).reset());
}

#[no_mangle]
pub unsafe extern "C" fn komaru_hw_decoder_free(decoder: *mut HardwareDecoder) {
    guard((), || drop(Box::from_raw(decoder)));
}

#[no_mangle]
pub unsafe extern "C" fn komaru_hw_decoder_note_pool(decoder: *mut HardwareDecoder, slots: u32) {
    guard((), || (*decoder).note_pool(slots));
}

#[no_mangle]
pub extern "C" fn komaru_media_video_opened() {
    media_stats::VIDEO_DECODERS.fetch_add(1, Relaxed);
}

#[no_mangle]
pub extern "C" fn komaru_media_video_closed() {
    media_stats::VIDEO_DECODERS.fetch_sub(1, Relaxed);
}

#[no_mangle]
pub extern "C" fn komaru_media_gpu_frame_opened() {
    media_stats::GPU_FRAMES.fetch_add(1, Relaxed);
}

#[no_mangle]
pub extern "C" fn komaru_media_gpu_frame_closed(_: *mut c_void, _: *mut u8) {
    media_stats::GPU_FRAMES.fetch_sub(1, Relaxed);
}

#[no_mangle]
pub extern "C" fn komaru_media_start_capture() -> u8 {
    guard(0, || u8::from(media_stats::start_capture().is_ok()))
}
