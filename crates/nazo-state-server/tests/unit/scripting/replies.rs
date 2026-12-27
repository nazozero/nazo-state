use super::*;

impl Packed {
    pub(in crate::scripting) fn wire(self) -> Vec<u8> {
        let mut out = Vec::new();
        resp::aggregate_header(
            &mut out,
            self.marker,
            if self.marker == b'%' {
                self.ends.len() / 2
            } else {
                self.ends.len()
            },
        );
        for item in self.items() {
            resp::bulk(&mut out, Some(item));
        }
        out
    }
}
