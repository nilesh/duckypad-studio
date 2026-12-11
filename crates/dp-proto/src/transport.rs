//! The byte pipe between this crate and a device.

use std::time::Duration;

use thiserror::Error;

use crate::packet::Packet;
use crate::{ProtoError, Reply, Request};

/// Default time to wait for a reply. The firmware answers within a few
/// milliseconds; SD operations on a slow card can take longer.
pub const DEFAULT_REPLY_TIMEOUT: Duration = Duration::from_millis(2000);

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("device disconnected")]
    Disconnected,
    #[error("no reply within {0:?}")]
    Timeout(Duration),
    #[error("HID I/O error: {0}")]
    Io(String),
    #[error(transparent)]
    Proto(#[from] ProtoError),
}

/// Sends and receives raw 64-byte packets.
pub trait Transport: Send {
    fn write(&mut self, packet: &Packet) -> Result<(), TransportError>;
    /// Waits up to `timeout` for one packet from the device.
    fn read(&mut self, timeout: Duration) -> Result<Packet, TransportError>;
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn write(&mut self, packet: &Packet) -> Result<(), TransportError> {
        (**self).write(packet)
    }
    fn read(&mut self, timeout: Duration) -> Result<Packet, TransportError> {
        (**self).read(timeout)
    }
}

/// Encodes `request`, sends it and reads one reply. Does not interpret the
/// status: BUSY handling belongs to the caller (`dp-device`).
pub fn transact<T: Transport + ?Sized>(
    transport: &mut T,
    request: &Request,
    timeout: Duration,
) -> Result<Reply, TransportError> {
    let packet = request.encode()?;
    tracing::trace!(?request, ?packet, "hid tx");
    transport.write(&packet)?;
    let reply = transport.read(timeout)?;
    tracing::trace!(packet = ?reply, "hid rx");
    Ok(Reply(reply))
}
