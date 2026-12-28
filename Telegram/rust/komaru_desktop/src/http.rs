use std::ffi::c_void;
use std::io::{self, Write};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

pub(crate) struct Handle(pub *mut c_void);

impl Handle {
    pub fn new(raw: *mut c_void) -> io::Result<Self> {
        (!raw.is_null())
            .then(|| Self(raw))
            .ok_or_else(io::Error::last_os_error)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

/// The parts are closed from the first one.
pub(crate) struct Request {
    pub request: Handle,
    pub _host: Handle,
    pub _session: Handle,
}

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Request {
    /// Nothing is sent yet.
    pub fn new(method: &str, host: &str, path: &str) -> io::Result<Self> {
        let (method, host, path) = (wide(method), wide(host), wide(path));
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("KomaruGram"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            if WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 15000) == 0 {
                return Err(io::Error::last_os_error());
            }
            let host = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                host.0,
                method.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            Ok(Self { request, _host: host, _session: session })
        }
    }

    /// Waits for the answer and gives its code.
    pub fn send(&self, headers: &str) -> io::Result<u32> {
        let request = self.request.0;
        let count = headers.encode_utf16().count() as u32;
        let headers = wide(headers);
        let headers = if count == 0 { null() } else { headers.as_ptr() };
        let mut code = 0u32;
        let mut size = size_of::<u32>() as u32;
        let done = unsafe {
            WinHttpSendRequest(request, headers, count, null(), 0, 0, 0) != 0
                && WinHttpReceiveResponse(request, null_mut()) != 0
                && WinHttpQueryHeaders(
                    request,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    (&raw mut code).cast(),
                    &mut size,
                    null_mut(),
                ) != 0
        };
        done.then_some(code).ok_or_else(io::Error::last_os_error)
    }
}

pub(crate) fn get(host: &str, path: &str, limit: u64, mut output: impl Write) -> io::Result<()> {
    let started = Instant::now();
    let mut remaining = limit;
    let whole = Request::new("GET", host, path)?;
    let request = &whole.request;
    let code = whole.send("")?;
    unsafe {
        if code != 200 {
            let kind = if code == 404 {
                io::ErrorKind::NotFound
            } else {
                io::ErrorKind::Other
            };
            return Err(io::Error::new(kind, format!("HTTP {code}")));
        }
        let mut buf = [0u8; 65536];
        loop {
            let mut count = 0;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut count,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if count == 0 {
                break;
            }
            if started.elapsed() > Duration::from_secs(300) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            remaining = remaining
                .checked_sub(u64::from(count))
                .ok_or(io::ErrorKind::InvalidData)?;
            output.write_all(&buf[..count as usize])?;
        }
    }
    Ok(())
}
