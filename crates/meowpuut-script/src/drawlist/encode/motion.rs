//! Encoders of the version-4 ops `POSE 0x5F`, `RIG 0x60` and `FIELD 0x61` (`MDL1.md` §3.9).

use super::*;

impl Encoder {
    /// `POSE 0x5F` in the open scope. Refused (and counted in `dropped_ops`) outside a scope or when out of range.
    pub fn pose(&mut self, pose: &Pose) -> bool {
        let (kind, payload) = pose.encode();
        if self.stack.is_empty() || Pose::parse(kind, &payload).is_none() {
            self.dropped_ops = self.dropped_ops.saturating_add(1);
            return false;
        }
        self.put_v4(OP_POSE, kind, &payload)
    }

    /// `RIG 0x60`, before the first piece that follows it: the list's next puppet.
    pub fn rig(&mut self, rig: &Rig) -> bool {
        let payload = rig.encode();
        if Rig::parse(&payload).is_none() {
            self.dropped_ops = self.dropped_ops.saturating_add(1);
            return false;
        }
        self.put_v4(OP_RIG, 0, &payload)
    }

    /// `FIELD 0x61`. One a list.
    pub fn field(&mut self, field: &Field) -> bool {
        let payload = field.encode();
        if Field::parse(&payload).is_none() {
            self.dropped_ops = self.dropped_ops.saturating_add(1);
            return false;
        }
        self.put_v4(OP_FIELD, 0, &payload)
    }

    fn put_v4(&mut self, opcode: u8, flags: u8, payload: &[u8]) -> bool {
        if !self.admit(4 + payload.len(), 0, 0) {
            return false;
        }
        self.need_v4();
        let pos = self.begin_op(opcode, flags);
        self.buf.extend_from_slice(payload);
        self.end_op(pos);
        true
    }

    pub(super) fn need_v4(&mut self) {
        self.need_v3();
        self.version = self.version.max(VERSION_V4);
    }
}
