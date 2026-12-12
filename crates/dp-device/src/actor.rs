//! The device actor: one thread owns the [`Session`] (DPS-020, DPS-021, DPS-024).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use dp_proto::DeviceInfo;

use crate::{Connector, DeviceError, Session, Timing};

/// What the rest of the app sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Ready {
        info: DeviceInfo,
        read_only: bool,
    },
    /// A file lease is held (dump or save in progress).
    FileAccess {
        info: DeviceInfo,
    },
    Resetting,
    /// The last connection attempt failed; the message says why.
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    StateChanged(ConnectionState),
}

type Job = Box<dyn FnOnce(&mut Actor) + Send>;

struct Shared {
    state: Mutex<ConnectionState>,
    lease_held: AtomicBool,
    subscribers: Mutex<Vec<Sender<DeviceEvent>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Actor {
    connector: Box<dyn Connector>,
    session: Option<Session>,
    timing: Timing,
    shared: Arc<Shared>,
}

impl Actor {
    fn set_state(&self, state: ConnectionState) {
        let mut cur = lock(&self.shared.state);
        if *cur == state {
            return;
        }
        *cur = state.clone();
        drop(cur);
        tracing::debug!(?state, "device state");
        lock(&self.shared.subscribers)
            .retain(|tx| tx.send(DeviceEvent::StateChanged(state.clone())).is_ok());
    }

    fn ready_state(&self) -> ConnectionState {
        match &self.session {
            None => ConnectionState::Disconnected,
            Some(s) if self.shared.lease_held.load(Ordering::SeqCst) => {
                ConnectionState::FileAccess {
                    info: s.info().clone(),
                }
            }
            Some(s) => ConnectionState::Ready {
                info: s.info().clone(),
                read_only: s.is_read_only(),
            },
        }
    }

    fn try_connect(&mut self) {
        match Session::connect(self.connector.as_mut(), &self.timing, None) {
            Ok(s) => {
                self.session = Some(s);
                let st = self.ready_state();
                self.set_state(st);
            }
            Err(DeviceError::NotFound) => self.set_state(ConnectionState::Disconnected),
            Err(e) => self.set_state(ConnectionState::Error(e.to_string())),
        }
    }

    /// Runs `f` on the session, connecting first if needed. Drops the session
    /// on a disconnect so the next poll reconnects.
    fn with_session<R>(
        &mut self,
        f: impl FnOnce(&mut Session) -> Result<R, DeviceError>,
    ) -> Result<R, DeviceError> {
        if self.session.is_none() {
            self.try_connect();
        }
        let session = self.session.as_mut().ok_or(DeviceError::NotFound)?;
        let result = f(session);
        if let Err(e) = &result
            && e.is_disconnect()
        {
            self.session = None;
            self.set_state(ConnectionState::Disconnected);
        }
        result
    }

    /// Resets the device if it is in File Access Mode, so keys work again.
    fn leave_file_access(&mut self) -> Result<(), DeviceError> {
        let Some(session) = self.session.take() else {
            return Ok(());
        };
        if !session.in_file_access_mode() {
            self.session = Some(session);
            return Ok(());
        }
        self.set_state(ConnectionState::Resetting);
        match session.reset(self.connector.as_mut()) {
            Ok(s) => {
                self.session = Some(s);
                let st = self.ready_state();
                self.set_state(st);
                Ok(())
            }
            Err(e) => {
                self.set_state(ConnectionState::Error(e.to_string()));
                Err(e)
            }
        }
    }

    /// Hot-plug check: reconnect if gone, ping if idle.
    fn poll(&mut self) {
        if self.shared.lease_held.load(Ordering::SeqCst) {
            return;
        }
        match &mut self.session {
            None => self.try_connect(),
            Some(s) => {
                if let Err(e) = s.refresh_info() {
                    if e.is_disconnect() || matches!(e, DeviceError::Timeout(_)) {
                        self.session = None;
                        self.set_state(ConnectionState::Disconnected);
                    }
                } else {
                    let st = self.ready_state();
                    self.set_state(st);
                }
            }
        }
    }
}

/// Cloneable handle to the device actor. The thread stops when every handle
/// (and lease) is dropped.
#[derive(Clone)]
pub struct DeviceHandle {
    tx: Sender<Job>,
    shared: Arc<Shared>,
    _thread: Arc<ThreadGuard>,
}

impl std::fmt::Debug for DeviceHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceHandle")
            .field("state", &*lock(&self.shared.state))
            .finish()
    }
}

struct ThreadGuard(Mutex<Option<JoinHandle<()>>>);

impl Drop for ThreadGuard {
    /// Runs after the last handle's sender is gone: waits for the actor to
    /// finish, including the final reset out of File Access Mode.
    fn drop(&mut self) {
        if let Some(t) = lock(&self.0).take() {
            let _ = t.join();
        }
    }
}

impl DeviceHandle {
    pub fn spawn(connector: Box<dyn Connector>, timing: Timing) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(ConnectionState::Disconnected),
            lease_held: AtomicBool::new(false),
            subscribers: Mutex::new(Vec::new()),
        });
        let (tx, rx) = mpsc::channel::<Job>();
        let mut actor = Actor {
            connector,
            session: None,
            timing: timing.clone(),
            shared: shared.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("duckypad-device".into())
            .spawn(move || {
                actor.try_connect();
                loop {
                    match rx.recv_timeout(timing.poll_interval) {
                        Ok(job) => job(&mut actor),
                        Err(RecvTimeoutError::Timeout) => actor.poll(),
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                // Never leave the device stuck in File Access Mode.
                let _ = actor.leave_file_access();
            })
            .ok();
        DeviceHandle {
            tx,
            shared,
            _thread: Arc::new(ThreadGuard(Mutex::new(thread))),
        }
    }

    pub fn state(&self) -> ConnectionState {
        lock(&self.shared.state).clone()
    }

    /// Receives every later state change.
    pub fn subscribe(&self) -> Receiver<DeviceEvent> {
        let (tx, rx) = mpsc::channel();
        lock(&self.shared.subscribers).push(tx);
        rx
    }

    fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Actor) -> Result<R, DeviceError> + Send + 'static,
    ) -> Result<R, DeviceError> {
        let (rtx, rrx) = mpsc::channel();
        self.tx
            .send(Box::new(move |a: &mut Actor| {
                let _ = rtx.send(f(a));
            }))
            .map_err(|_| DeviceError::Disconnected)?;
        rrx.recv().map_err(|_| DeviceError::Disconnected)?
    }

    /// Runs `f` on the device thread. Fails with [`DeviceError::Leased`] while
    /// a file lease is held, because commands outside the lease would interleave
    /// with a transfer.
    pub fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Session) -> Result<R, DeviceError> + Send + 'static,
    ) -> Result<R, DeviceError> {
        if self.shared.lease_held.load(Ordering::SeqCst) {
            return Err(DeviceError::Leased);
        }
        self.call(move |a| {
            if a.shared.lease_held.load(Ordering::SeqCst) {
                return Err(DeviceError::Leased);
            }
            a.with_session(f)
        })
    }

    /// Takes exclusive file access (dump or save). Other callers, including
    /// the auto-switcher, get [`DeviceError::Leased`] until the lease drops.
    /// Dropping the lease resets the device if it entered File Access Mode.
    pub fn lease(&self) -> Result<FileLease, DeviceError> {
        if self
            .shared
            .lease_held
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(DeviceError::Leased);
        }
        let lease = FileLease {
            handle: self.clone(),
        };
        self.call(|a| {
            let st = a.ready_state();
            a.set_state(st);
            Ok(())
        })?;
        Ok(lease)
    }
}

/// Exclusive access for a file transfer. See [`DeviceHandle::lease`].
pub struct FileLease {
    handle: DeviceHandle,
}

impl std::fmt::Debug for FileLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileLease")
    }
}

impl FileLease {
    pub fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Session) -> Result<R, DeviceError> + Send + 'static,
    ) -> Result<R, DeviceError> {
        self.handle.call(move |a| a.with_session(f))
    }

    /// Ends the lease now: resets the device if needed and reports the result.
    pub fn finish(self) -> Result<(), DeviceError> {
        let r = self.handle.call(|a| a.leave_file_access());
        self.release();
        r
    }

    fn release(&self) {
        self.handle.shared.lease_held.store(false, Ordering::SeqCst);
        let _ = self.handle.call(|a| {
            let st = a.ready_state();
            a.set_state(st);
            Ok(())
        });
    }
}

impl Drop for FileLease {
    fn drop(&mut self) {
        if self.handle.shared.lease_held.load(Ordering::SeqCst) {
            let _ = self.handle.call(|a| a.leave_file_access());
            self.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeConnector;
    use dp_proto::fake::FakeDuckyPad;
    use std::time::Duration;

    fn fake() -> FakeDuckyPad {
        FakeDuckyPad::with_files([
            ("/profile_info.txt", &b"1 A\n2 B\n"[..]),
            ("/profile_A/config.txt", b""),
            ("/profile_B/config.txt", b""),
        ])
    }

    fn wait_for(rx: &Receiver<DeviceEvent>, pred: impl Fn(&ConnectionState) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if let Ok(DeviceEvent::StateChanged(s)) = rx.recv_timeout(Duration::from_millis(50))
                && pred(&s)
            {
                return;
            }
        }
        panic!("state not reached");
    }

    #[test]
    fn connects_and_serialises_requests() {
        let d = fake();
        let h = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
        let serial = h.run(|s| Ok(s.serial())).unwrap();
        assert_eq!(serial, "78426107");
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let h = h.clone();
                std::thread::spawn(move || h.run(|s| s.next_profile()))
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap();
        }
        assert!(matches!(h.state(), ConnectionState::Ready { .. }));
    }

    #[test]
    fn hot_plug_events() {
        let d = fake();
        let h = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
        let rx = h.subscribe();
        h.run(|_| Ok(())).unwrap();
        d.unplug();
        wait_for(&rx, |s| *s == ConnectionState::Disconnected);
        d.plug_in();
        wait_for(&rx, |s| matches!(s, ConnectionState::Ready { .. }));
    }

    #[test]
    fn lease_blocks_others_and_resets_on_drop() {
        let d = fake();
        let h = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
        let lease = h.lease().unwrap();
        assert!(matches!(h.state(), ConnectionState::FileAccess { .. }));
        assert!(matches!(
            h.run(|s| s.next_profile()),
            Err(DeviceError::Leased)
        ));
        assert!(matches!(h.lease(), Err(DeviceError::Leased)));
        let n = lease.run(|s| s.walk_sd().map(|e| e.len())).unwrap();
        assert_eq!(n, 2);
        assert!(d.state().file_access_mode);
        drop(lease);
        assert!(!d.state().file_access_mode, "reset after the lease");
        assert_eq!(d.state().resets, 1);
        assert!(matches!(h.state(), ConnectionState::Ready { .. }));
        h.run(|s| s.next_profile()).unwrap();
    }

    #[test]
    fn lease_without_file_access_does_not_reset() {
        let d = fake();
        let h = DeviceHandle::spawn(Box::new(FakeConnector::new(d.clone())), Timing::fast());
        let lease = h.lease().unwrap();
        lease.run(|s| s.refresh_info().map(drop)).unwrap();
        lease.finish().unwrap();
        assert_eq!(d.state().resets, 0);
    }

    #[test]
    fn no_device_reports_not_found() {
        let d = fake();
        d.unplug();
        let h = DeviceHandle::spawn(Box::new(FakeConnector::new(d)), Timing::fast());
        assert!(matches!(
            h.run(|s| Ok(s.serial())),
            Err(DeviceError::NotFound)
        ));
        assert_eq!(h.state(), ConnectionState::Disconnected);
    }
}
