use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub color: Option<u32>,
    pub alpha: u8,
}

pub type List = HashMap<i64, Face>;

pub fn parse(data: &str) -> List {
    let mut list = List::new();
    for line in data.lines() {
        let mut fields = line.split(',').map(str::trim);
        let Some(id) = fields
            .next()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v > 0)
        else {
            continue;
        };
        let color = |field: Option<&str>, fallback| match field.and_then(|v| v.strip_prefix('#')) {
            Some(v) if v.eq_ignore_ascii_case("md3") => None,
            Some(v) if v.len() == 6 => u32::from_str_radix(v, 16)
                .ok()
                .map(Some)
                .unwrap_or(fallback),
            _ => fallback,
        };
        let particles = color(fields.next(), Some(0xffad32));
        let color = color(fields.next(), particles);
        let alpha = fields
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(255)
            .clamp(0, 255) as u8;
        list.entry(id).or_insert(Face { color, alpha });
    }
    list
}

#[cfg(windows)]
pub fn fetch(developers: bool) -> Option<List> {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows_sys::{Win32::Networking::WinHttp::*, core::w};

    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void) -> Option<Self> {
            (!raw.is_null()).then(|| Self(raw))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }

    let path = if developers {
        w!("/svatoshgpt/300f51e5b67854aa23ab5b592bca0aa8/raw/badges.txt")
    } else {
        w!("/svatoshgpt/300f51e5b67854aa23ab5b592bca0aa8/raw/donates.txt")
    };
    let mut data = Vec::new();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("KomaruGram"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 15000) == 0 {
            return None;
        }
        let host = Handle::new(WinHttpConnect(
            session.0,
            w!("gist.githubusercontent.com"),
            443,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            path,
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return None;
        }
        let mut code = 0u32;
        let mut size = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut code).cast(),
            &mut size,
            null_mut(),
        ) == 0
            || code != 200
        {
            return None;
        }
        let mut buf = [0u8; 8192];
        loop {
            let mut count = 0;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut count,
            ) == 0
                || data.len() + count as usize > 1024 * 1024
            {
                return None;
            }
            if count == 0 {
                break;
            }
            data.extend_from_slice(&buf[..count as usize]);
        }
    }
    Some(parse(std::str::from_utf8(&data).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_original_badge_colors_and_ignores_invalid_peers() {
        let list = parse("# comment\n0\n-1\nabc\n123,#00AA00,#333366,128\n123\n44,#MD3\n45,#bad\n");
        assert_eq!(list.len(), 3);
        assert_eq!(
            list[&123],
            Face {
                color: Some(0x333366),
                alpha: 128
            }
        );
        assert_eq!(list[&44].color, None);
        assert_eq!(list[&45].color, Some(0xffad32));
    }
}
