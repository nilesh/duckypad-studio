use crate::ProtoError;

/// Every packet is 64 bytes, both directions (`CUSTOM_HID_EPIN_SIZE`).
pub const PACKET_LEN: usize = 64;
/// Report ID of packets sent to the device ("usage ID, always 5").
pub const REPORT_ID_TO_DEVICE: u8 = 0x05;
/// Report ID of packets from the device (`HID_DP_TO_PC_USAGE_ID`).
pub const REPORT_ID_FROM_DEVICE: u8 = 0x04;
/// First payload byte.
pub const PAYLOAD_OFFSET: usize = 3;

/// A raw 64-byte packet.
#[derive(Clone, PartialEq, Eq)]
pub struct Packet(pub [u8; PACKET_LEN]);

impl Packet {
    /// A packet to the device: report ID set, everything else zero.
    pub fn to_device() -> Self {
        let mut b = [0u8; PACKET_LEN];
        b[0] = REPORT_ID_TO_DEVICE;
        Packet(b)
    }

    /// A packet from the device: report ID set, status OK, everything else zero.
    pub fn from_device() -> Self {
        let mut b = [0u8; PACKET_LEN];
        b[0] = REPORT_ID_FROM_DEVICE;
        Packet(b)
    }

    /// Wraps bytes read from the device. Checks length and report ID.
    pub fn parse_reply(bytes: &[u8]) -> Result<Self, ProtoError> {
        let arr: [u8; PACKET_LEN] = bytes
            .try_into()
            .map_err(|_| ProtoError::BadLength(bytes.len()))?;
        if arr[0] != REPORT_ID_FROM_DEVICE {
            return Err(ProtoError::BadReportId(arr[0]));
        }
        Ok(Packet(arr))
    }

    pub fn as_bytes(&self) -> &[u8; PACKET_LEN] {
        &self.0
    }

    /// Copies `data` into the payload starting at byte 3. Fails if it does not fit.
    pub(crate) fn put_payload(&mut self, data: &[u8]) -> Result<(), ProtoError> {
        let max = PACKET_LEN - PAYLOAD_OFFSET;
        let dst = self
            .0
            .get_mut(PAYLOAD_OFFSET..PAYLOAD_OFFSET + data.len())
            .ok_or(ProtoError::ChunkTooLong {
                len: data.len(),
                max,
            })?;
        dst.copy_from_slice(data);
        Ok(())
    }

    /// Reads a zero-terminated ASCII string starting at `start`. Stops at the
    /// first zero or the end of the packet.
    pub(crate) fn cstr_at(&self, start: usize) -> String {
        let tail = self.0.get(start..).unwrap_or(&[]);
        let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
        tail.get(..end)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_default()
    }
}

impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Trim trailing zeros so logs stay short.
        let last = self.0.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        write!(f, "Packet[")?;
        for (i, b) in self.0.iter().take(last.max(3)).enumerate() {
            if i > 0 {
                write!(f, " ")?;
            }
            write!(f, "{b:02x}")?;
        }
        write!(f, "]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_must_be_64_bytes_with_report_id_4() {
        assert_eq!(
            Packet::parse_reply(&[4u8; 10]),
            Err(ProtoError::BadLength(10))
        );
        let mut b = [0u8; 64];
        b[0] = 5;
        assert_eq!(Packet::parse_reply(&b), Err(ProtoError::BadReportId(5)));
        b[0] = 4;
        assert!(Packet::parse_reply(&b).is_ok());
    }

    #[test]
    fn payload_bounds() {
        let mut p = Packet::to_device();
        assert!(p.put_payload(&[1u8; 61]).is_ok());
        assert_eq!(
            p.put_payload(&[1u8; 62]),
            Err(ProtoError::ChunkTooLong { len: 62, max: 61 })
        );
    }

    #[test]
    fn cstr_stops_at_zero_or_end() {
        let mut p = Packet::from_device();
        p.0[2..6].copy_from_slice(b"/abc");
        assert_eq!(p.cstr_at(2), "/abc");
        let mut full = Packet::from_device();
        full.0[3..].fill(b'x');
        assert_eq!(full.cstr_at(3).len(), 61);
        assert_eq!(full.cstr_at(200), "");
    }

    #[test]
    fn debug_trims_zeros() {
        let p = Packet::to_device();
        assert_eq!(format!("{p:?}"), "Packet[05 00 00]");
    }
}
