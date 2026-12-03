//! A firmware area held in memory, for tests and for building interfaces with no player attached. It records
//! every operation and can be told to misbehave.

use crate::BlockDevice;
use std::io;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Read(u64, usize),
    Write(u64, usize),
    Sync,
}

#[derive(Debug, Default)]
pub struct MemDevice {
    pub bytes: Vec<u8>,
    pub log: Vec<Op>,
    /// Flip the first byte returned by this read, counting from 1.
    pub corrupt_read_number: Option<usize>,
    /// Accept, and silently discard, any write that starts here.
    pub drop_writes_at: Option<u64>,
    reads: usize,
}

impl MemDevice {
    pub fn new(bytes: Vec<u8>) -> MemDevice {
        MemDevice { bytes, ..MemDevice::default() }
    }
}

impl BlockDevice for MemDevice {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.log.push(Op::Read(offset, buf.len()));
        let start = offset as usize;
        buf.copy_from_slice(&self.bytes[start..start + buf.len()]);
        self.reads += 1;
        if self.corrupt_read_number == Some(self.reads) {
            buf[0] ^= 0xff;
        }
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.log.push(Op::Write(offset, data.len()));
        if self.drop_writes_at != Some(offset) {
            let start = offset as usize;
            self.bytes[start..start + data.len()].copy_from_slice(data);
        }
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        self.log.push(Op::Sync);
        Ok(())
    }
}
