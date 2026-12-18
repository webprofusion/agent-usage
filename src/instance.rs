//! Claim the dashboard before starting GPUI, the tray or any provider work.
use crate::Event;
use async_channel::Sender;
use std::io;

pub fn start(background: bool, tx: Sender<Event>) -> io::Result<bool> {
    let Some(listener) = platform::claim("agent-usage", background)? else {
        return Ok(false);
    };
    std::thread::Builder::new()
        .name("reopen".into())
        .spawn(move || {
            while listener.wait().is_ok() {
                if tx.try_send(Event::Show).is_err() {
                    break;
                }
            }
        })?;
    Ok(true)
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    };

    pub struct Listener(OwnedHandle);

    pub fn claim(name: &str, background: bool) -> io::Result<Option<Listener>> {
        // One auto-reset event per Windows login session. A signal sent during
        // startup stays pending until the listener starts waiting.
        let name: Vec<_> = format!("Local\\Webprofusion.{name}.Show\0")
            .encode_utf16()
            .collect();
        // SAFETY: name is null-terminated. The returned handle is owned once,
        // and stays open for the lifetime of all waits and signals.
        unsafe {
            let raw = CreateEventW(null(), 0, 0, name.as_ptr());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let existing = GetLastError() == ERROR_ALREADY_EXISTS;
            let handle = OwnedHandle::from_raw_handle(raw);
            if !existing {
                return Ok(Some(Listener(handle)));
            }
            if !background && SetEvent(raw) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(None)
    }

    impl Listener {
        pub fn wait(&self) -> io::Result<()> {
            // SAFETY: the borrow keeps the event open until the wait completes.
            if unsafe { WaitForSingleObject(self.0.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
    }

    #[test]
    fn only_a_foreground_relaunch_signals_the_owner() -> io::Result<()> {
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
        let name = format!("agent-usage-test-{}", std::process::id());
        let owner = claim(&name, true)?.unwrap();
        // SAFETY: owner outlives every non-blocking wait below.
        let poll = || unsafe { WaitForSingleObject(owner.0.as_raw_handle(), 0) };
        assert!(claim(&name, true)?.is_none());
        assert_eq!(poll(), WAIT_TIMEOUT);
        assert!(claim(&name, false)?.is_none());
        assert_eq!(poll(), WAIT_OBJECT_0);
        assert_eq!(poll(), WAIT_TIMEOUT);
        drop(owner);
        assert!(claim(&name, false)?.is_some());
        Ok(())
    }
}

#[cfg(unix)]
mod platform {
    use std::fs::{DirBuilder, File};
    use std::io::{self, ErrorKind};
    use std::os::unix::{fs::DirBuilderExt, net::UnixDatagram};

    pub struct Listener(UnixDatagram);

    pub fn claim(name: &str, background: bool) -> io::Result<Option<Listener>> {
        let root = dirs::runtime_dir()
            .or_else(dirs::home_dir)
            .ok_or_else(|| io::Error::other("No user directory for Agent Usage"))?;
        claim_in(&root.join(format!(".{name}")), background)
    }

    fn claim_in(dir: &std::path::Path, background: bool) -> io::Result<Option<Listener>> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        // Serialize startup only. A crashed process can leave a socket path
        // behind, so probe it under the lock before replacing it.
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("lock"))?;
        lock.lock()?;
        let path = dir.join("show.sock");
        let client = UnixDatagram::unbound()?;
        match client.connect(&path) {
            Ok(()) => {
                if !background {
                    client.send(b"show")?;
                }
                return Ok(None);
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => std::fs::remove_file(&path)?,
            Err(e) => return Err(e),
        }
        UnixDatagram::bind(path).map(Listener).map(Some)
    }

    impl Listener {
        pub fn wait(&self) -> io::Result<()> {
            self.0.recv(&mut [0; 4]).map(|_| ())
        }
    }

    #[test]
    fn relaunch_signals_the_owner_and_recovers_a_stale_socket() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("au-test-{}", std::process::id()));
        let owner = claim_in(&dir, true)?.unwrap();
        owner.0.set_nonblocking(true)?;
        assert!(claim_in(&dir, true)?.is_none());
        assert_eq!(owner.wait().unwrap_err().kind(), ErrorKind::WouldBlock);
        assert!(claim_in(&dir, false)?.is_none());
        owner.wait()?;
        drop(owner);
        assert!(claim_in(&dir, false)?.is_some());
        std::fs::remove_file(dir.join("show.sock"))?;
        std::fs::remove_file(dir.join("lock"))?;
        std::fs::remove_dir(dir)
    }
}
