// SPDX-License-Identifier: MPL-2.0
//! Arthur's log lines, assembled before they are written.
//!
//! The WM and Arthur share the serial console. A line Arthur wrote in
//! fragments (one `sys_write` per piece) let a whole WM line land inside it,
//! and the boot script, which matches whole lines, never saw either one
//! (`login_arthur_permission` step 38: "...action=PERMISSION lend refused
//! reason=locked\nread path=/neofs/escape.txt status=31"). Each line is now
//! one write: the assembler holds the fragments and writes at the newline,
//! or when its buffer is full (a line longer than [`LOG_LINE_CAP`] is
//! written in [`LOG_LINE_CAP`]-byte pieces, as before).

/// The longest line written in one piece.
pub const LOG_LINE_CAP: usize = 512;

pub struct LineAssembler {
    len: usize,
    buf: [u8; LOG_LINE_CAP],
}

impl LineAssembler {
    pub const fn new() -> Self {
        Self {
            len: 0,
            buf: [0; LOG_LINE_CAP],
        }
    }

    /// Add `bytes`; `write` gets each finished line (newline included), or
    /// a full buffer, as one slice.
    pub fn push(&mut self, bytes: &[u8], mut write: impl FnMut(&[u8])) {
        for &byte in bytes {
            self.buf[self.len] = byte;
            self.len += 1;
            if byte == b'\n' || self.len == LOG_LINE_CAP {
                write(&self.buf[..self.len]);
                self.len = 0;
            }
        }
    }

    /// Write whatever is held for a line not yet ended (a process about to
    /// exit), as one write, and empty the buffer. Nothing held: no write.
    pub fn flush(&mut self, mut write: impl FnMut(&[u8])) {
        if self.len > 0 {
            write(&self.buf[..self.len]);
            self.len = 0;
        }
    }

    /// Bytes held for a line not yet ended (the host tests' view).
    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.len
    }
}

impl Default for LineAssembler {
    fn default() -> Self {
        Self::new()
    }
}
