//! Custom: the named pipe a running Rio listens on, and the `rio cli`
//! client for it.
//!
//! Security: the pipe's DACL grants access to the current user's SID only,
//! remote clients are rejected, and the first instance is created with
//! FILE_FLAG_FIRST_PIPE_INSTANCE so another process can't pre-create (squat)
//! the name. Clients connect with SECURITY_IDENTIFICATION so a server can't
//! impersonate them.
//!
//! Each connection is one request line and one response line, served on
//! its own thread with a deadline, so a slow or silent client never blocks
//! the next one.

use super::protocol::{encode, parse_request, Request, Response, MAX_LINE};
use std::io;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND,
    ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_GENERIC_WRITE, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcessToken,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};

/// How long one connection may take to send its request or read the reply.
pub const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// A handle closed on drop.
struct Owned(HANDLE);

// SAFETY: a kernel handle may be used from any thread.
unsafe impl Send for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: we own this handle and close it exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// The pipe's security descriptor, kept for the life of the process.
struct Descriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is immutable after creation and only read.
unsafe impl Send for Descriptor {}
unsafe impl Sync for Descriptor {}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

/// `D:P(A;;GA;;;<current user SID>)`: full access for this user, nobody else.
pub fn current_user_sddl() -> io::Result<String> {
    // SAFETY: standard token query; every buffer is sized from the first
    // GetTokenInformation call and every allocation is freed.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(last_error());
        }
        let token = Owned(token);
        let mut len = 0u32;
        GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut len);
        if len == 0 {
            return Err(last_error());
        }
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) == 0 {
            return Err(last_error());
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_str = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid_str) == 0 {
            return Err(last_error());
        }
        let n = (0..).take_while(|&i| *sid_str.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(sid_str, n));
        LocalFree(sid_str.cast());
        Ok(format!("D:P(A;;GA;;;{sid})"))
    }
}

fn security_descriptor() -> io::Result<Descriptor> {
    let sddl = wide(&current_user_sddl()?);
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; the descriptor is LocalAlloc'd and
    // intentionally kept alive for the whole process.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    Ok(Descriptor(sd))
}

fn create_instance(name: &[u16], sd: &Descriptor, first: bool) -> io::Result<Owned> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: valid NUL-terminated name and attributes for the call.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            MAX_LINE as u32,
            MAX_LINE as u32,
            0,
            &attributes,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    Ok(Owned(handle))
}

/// One overlapped operation's state; waits for completion before drop.
struct Io {
    ov: Box<OVERLAPPED>,
    _event: Owned,
}

impl Io {
    fn new() -> io::Result<Self> {
        // SAFETY: manual-reset, initially unsignalled, unnamed event.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(last_error());
        }
        // SAFETY: OVERLAPPED is plain data; zeroed is its documented init.
        let mut ov: Box<OVERLAPPED> = Box::new(unsafe { std::mem::zeroed() });
        ov.hEvent = event;
        Ok(Io {
            ov,
            _event: Owned(event),
        })
    }

    /// Finishes an operation that returned `started`. `None` deadline waits
    /// forever. On timeout the operation is cancelled before returning.
    fn finish(
        &mut self,
        handle: HANDLE,
        started: i32,
        deadline: Option<Instant>,
    ) -> io::Result<u32> {
        // SAFETY: `self.ov` stays boxed and alive until the operation has
        // completed or been cancelled and waited for.
        unsafe {
            let mut n = 0u32;
            if started != 0 {
                GetOverlappedResult(handle, &*self.ov, &mut n, 0);
                return Ok(n);
            }
            let err = GetLastError();
            if err != ERROR_IO_PENDING {
                return Err(io::Error::from_raw_os_error(err as i32));
            }
            let wait_ms = match deadline {
                None => u32::MAX,
                Some(d) => d.saturating_duration_since(Instant::now()).as_millis() as u32,
            };
            if GetOverlappedResultEx(handle, &*self.ov, &mut n, wait_ms, 0) != 0 {
                return Ok(n);
            }
            let err = GetLastError();
            if err == WAIT_TIMEOUT {
                CancelIoEx(handle, &*self.ov);
                GetOverlappedResult(handle, &*self.ov, &mut n, 1);
                return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe timed out"));
            }
            Err(io::Error::from_raw_os_error(err as i32))
        }
    }
}

enum LineRead {
    Line(String),
    TooLong,
    Closed,
}

fn read_line(handle: HANDLE, deadline: Instant) -> io::Result<LineRead> {
    let mut data: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 4096];
    loop {
        if let Some(pos) = data.iter().position(|&b| b == b'\n') {
            data.truncate(pos);
            return Ok(LineRead::Line(String::from_utf8_lossy(&data).into_owned()));
        }
        if data.len() > MAX_LINE {
            return Ok(LineRead::TooLong);
        }
        let mut io = Io::new()?;
        // SAFETY: `chunk` and `io.ov` outlive the operation (finish waits).
        let started = unsafe {
            ReadFile(
                handle,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                std::ptr::null_mut(),
                &mut *io.ov,
            )
        };
        match io.finish(handle, started, Some(deadline)) {
            Ok(0) => return Ok(LineRead::Closed),
            Ok(n) => data.extend_from_slice(&chunk[..n as usize]),
            Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => {
                return Ok(LineRead::Closed)
            }
            Err(e) => return Err(e),
        }
    }
}

fn write_all(handle: HANDLE, bytes: &[u8], deadline: Instant) -> io::Result<()> {
    let mut written = 0;
    while written < bytes.len() {
        let rest = &bytes[written..];
        let mut io = Io::new()?;
        // SAFETY: `bytes` and `io.ov` outlive the operation (finish waits).
        let started = unsafe {
            WriteFile(
                handle,
                rest.as_ptr(),
                rest.len() as u32,
                std::ptr::null_mut(),
                &mut *io.ov,
            )
        };
        written += io.finish(handle, started, Some(deadline))? as usize;
    }
    Ok(())
}

fn serve_connection<F: Fn(Request) -> Response>(pipe: Owned, handler: &F) {
    let deadline = Instant::now() + IO_TIMEOUT;
    let response = match read_line(pipe.0, deadline) {
        Ok(LineRead::Line(line)) => match parse_request(&line) {
            Ok(request) => handler(request),
            Err(error) => Response::err(error),
        },
        Ok(LineRead::TooLong) => Response::err(format!("request longer than {MAX_LINE} bytes")),
        Ok(LineRead::Closed) | Err(_) => return,
    };
    let reply_deadline = Instant::now() + IO_TIMEOUT;
    if write_all(pipe.0, encode(&response).as_bytes(), reply_deadline).is_ok() {
        // SAFETY: flushing and disconnecting our own pipe instance.
        unsafe {
            FlushFileBuffers(pipe.0);
        }
    }
    // SAFETY: as above.
    unsafe {
        DisconnectNamedPipe(pipe.0);
    }
}

/// Serves `name` on a background thread. Fails if the name is taken.
pub fn serve<F>(name: &str, handler: F) -> io::Result<()>
where
    F: Fn(Request) -> Response + Send + Sync + 'static,
{
    let wide_name = wide(name);
    let sd = security_descriptor()?;
    let first = create_instance(&wide_name, &sd, true)?;
    let handler = std::sync::Arc::new(handler);
    let thread_name = name.to_string();
    std::thread::Builder::new()
        .name("rio-ipc".into())
        .spawn(move || {
            let mut next = Some(first);
            loop {
                let pipe = match next.take() {
                    Some(pipe) => pipe,
                    None => match create_instance(&wide_name, &sd, false) {
                        Ok(pipe) => pipe,
                        Err(err) => {
                            tracing::error!("rio-ipc {thread_name}: {err}");
                            return;
                        }
                    },
                };
                let connected = match Io::new() {
                    // SAFETY: `io.ov` outlives the connect (finish waits).
                    Ok(mut io) => {
                        let started = unsafe { ConnectNamedPipe(pipe.0, &mut *io.ov) };
                        if started == 0 && unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
                            Ok(0)
                        } else {
                            io.finish(pipe.0, started, None)
                        }
                    }
                    Err(err) => Err(err),
                };
                if let Err(err) = connected {
                    tracing::warn!("rio-ipc {thread_name}: connect failed: {err}");
                    continue;
                }
                let handler = handler.clone();
                let _ = std::thread::Builder::new()
                    .name("rio-ipc-conn".into())
                    .spawn(move || serve_connection(pipe, &*handler));
            }
        })?;
    Ok(())
}

/// Sends one request to the Rio serving `name` and waits for its reply.
pub fn request(name: &str, req: &Request, timeout: Duration) -> io::Result<Response> {
    let deadline = Instant::now() + timeout;
    let wide_name = wide(name);
    let pipe = loop {
        // SAFETY: valid NUL-terminated name; null security attributes.
        let handle = unsafe {
            CreateFileW(
                wide_name.as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                std::ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            break Owned(handle);
        }
        // SAFETY: reading the calling thread's last error.
        let err = unsafe { GetLastError() };
        if err == ERROR_FILE_NOT_FOUND {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no Rio is listening on {name}"),
            ));
        }
        if err != ERROR_PIPE_BUSY {
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "Rio pipe is busy"));
        }
        // SAFETY: valid NUL-terminated name.
        unsafe { WaitNamedPipeW(wide_name.as_ptr(), left.as_millis().max(1) as u32) };
    };
    write_all(pipe.0, encode(req).as_bytes(), deadline)?;
    match read_line(pipe.0, deadline)? {
        LineRead::Line(line) => serde_json::from_str(&line)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        LineRead::TooLong => Err(io::Error::new(io::ErrorKind::InvalidData, "reply too long")),
        LineRead::Closed => Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Rio closed the pipe without replying",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::protocol::SplitRequest;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn unique_name() -> String {
        static N: AtomicUsize = AtomicUsize::new(0);
        format!(
            r"\\.\pipe\rio-ipc-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        )
    }

    /// Plain synchronous client for sending raw bytes.
    fn raw_exchange(name: &str, bytes: &[u8]) -> String {
        let mut file = (0..50)
            .find_map(|_| {
                std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(name)
                    .map_err(|_| std::thread::sleep(Duration::from_millis(20)))
                    .ok()
            })
            .expect("pipe never became available");
        file.write_all(bytes).unwrap();
        let mut out = String::new();
        let _ = file.read_to_string(&mut out);
        out
    }

    #[test]
    fn ping_round_trip() {
        let name = unique_name();
        serve(&name, |_| Response::ok()).unwrap();
        let reply = request(&name, &Request::Ping, Duration::from_secs(2)).unwrap();
        assert!(reply.ok);
    }

    #[test]
    fn split_reaches_handler() {
        let name = unique_name();
        serve(&name, |req| match req {
            Request::Split(split) => Response::pane(split.args.len()),
            Request::Ping => Response::ok(),
        })
        .unwrap();
        let req = Request::Split(SplitRequest {
            exe: "powershell".into(),
            args: vec!["-File".into(), r"C:\a b\x.ps1".into()],
            cwd: std::env::temp_dir().to_string_lossy().into_owned(),
            target_pane: None,
            down: false,
        });
        let reply = request(&name, &req, Duration::from_secs(2)).unwrap();
        assert_eq!(reply.pane, Some(2));
    }

    #[test]
    fn oversize_and_garbage_requests_get_errors() {
        let name = unique_name();
        serve(&name, |_| Response::ok()).unwrap();
        let garbage: serde_json::Value =
            serde_json::from_str(raw_exchange(&name, b"{not json\n").trim()).unwrap();
        assert_eq!(garbage["ok"], false);
        let mut huge = vec![b'x'; MAX_LINE + 1];
        huge.push(b'\n');
        let too_long: serde_json::Value =
            serde_json::from_str(raw_exchange(&name, &huge).trim()).unwrap();
        assert_eq!(too_long["ok"], false);
        assert!(request(&name, &Request::Ping, Duration::from_secs(2)).unwrap().ok);
    }

    #[test]
    fn silent_client_does_not_block_next() {
        let name = unique_name();
        serve(&name, |_| Response::ok()).unwrap();
        let _silent = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&name)
            .unwrap();
        let started = Instant::now();
        assert!(request(&name, &Request::Ping, Duration::from_secs(2)).unwrap().ok);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn second_server_on_same_name_fails() {
        let name = unique_name();
        serve(&name, |_| Response::ok()).unwrap();
        assert!(serve(&name, |_| Response::ok()).is_err());
    }

    #[test]
    fn missing_pipe_is_not_found() {
        let err = request(&unique_name(), &Request::Ping, Duration::from_millis(200))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn sddl_names_only_current_user() {
        let sddl = current_user_sddl().unwrap();
        assert!(sddl.starts_with("D:P(A;;GA;;;S-1-5-"), "{sddl}");
        assert_eq!(sddl.matches("(A;").count(), 1);
    }
}
