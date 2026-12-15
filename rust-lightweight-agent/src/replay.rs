//! A new receiver and outbox are created for every authenticated binding.
use crate::wire::Fault;
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, fmt::Write};
pub const MAX_FRAME: usize = 65536;
pub const MAX_PENDING: usize = 2 * 1024 * 1024;
pub const MAX_CANDIDATE: usize = 4 * 1024 * 1024;
const RAW: usize = 32768;

pub fn sha(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(text, "{b:02x}").unwrap();
    }
    text
}

#[derive(Debug, PartialEq)]
pub enum Disposition {
    New,
    Duplicate,
}
#[derive(Default)]
pub struct Replay {
    hashes: Vec<[u8; 32]>,
}
impl Replay {
    pub fn through(&self) -> u64 {
        self.hashes.len() as u64
    }
    pub fn accept(&mut self, seq: u64, digest: [u8; 32]) -> Result<Disposition, Fault> {
        if seq == 0 || seq > self.through() + 1 {
            return Err(Fault::Protocol);
        }
        if let Some(old) = self.hashes.get(seq as usize - 1) {
            return if old == &digest {
                Ok(Disposition::Duplicate)
            } else {
                Err(Fault::Protocol)
            };
        }
        if self.hashes.len() >= MAX_PENDING / 32 {
            return Err(Fault::Limit);
        }
        self.hashes.push(digest);
        Ok(Disposition::New)
    }
}
#[derive(Default)]
pub struct Outbox {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
    through: u64,
}
impl Outbox {
    pub fn next_seq(&self) -> u64 {
        self.through + self.frames.len() as u64 + 1
    }
    pub fn push(&mut self, data: Vec<u8>) -> Result<u64, Fault> {
        if data.is_empty() || data.len() > MAX_FRAME {
            return Err(Fault::Limit);
        }
        if data.len() > MAX_PENDING - self.bytes {
            return Err(Fault::Overflow);
        }
        let seq = self.next_seq();
        self.bytes += data.len();
        self.frames.push_back(data);
        Ok(seq)
    }
    pub fn ack(&mut self, seq: u64) -> Result<(), Fault> {
        if seq >= self.next_seq() {
            return Err(Fault::Protocol);
        }
        while self.through < seq {
            self.bytes -= self.frames.pop_front().ok_or(Fault::Protocol)?.len();
            self.through += 1;
        }
        Ok(())
    }
    pub fn pending(&self) -> impl Iterator<Item = &[u8]> {
        self.frames.iter().map(Vec::as_slice)
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Chunk {
    pub candidate_id: String,
    pub offset: usize,
    pub total_bytes: usize,
    pub sha256: String,
    pub data: String,
}
pub fn chunks<'a>(id: &'a str, bytes: &'a [u8]) -> Result<impl Iterator<Item = Chunk> + 'a, Fault> {
    if bytes.is_empty() || bytes.len() > MAX_CANDIDATE || id.trim().is_empty() || id.len() > 256 {
        return Err(Fault::Limit);
    }
    let digest = sha(bytes);
    Ok(bytes.chunks(RAW).enumerate().map(move |(i, data)| Chunk {
        candidate_id: id.into(),
        offset: i * RAW,
        total_bytes: bytes.len(),
        sha256: digest.clone(),
        data: BASE64_STANDARD.encode(data),
    }))
}
#[derive(Default)]
pub struct Assembly {
    key: Option<(String, String, usize)>,
    bytes: Vec<u8>,
}
impl Assembly {
    pub fn add(&mut self, part: &Chunk) -> Result<Option<Vec<u8>>, Fault> {
        if part.offset != self.bytes.len()
            || !(1..=MAX_CANDIDATE).contains(&part.total_bytes)
            || part.data.len() > RAW.div_ceil(3) * 4
            || part.candidate_id.trim().is_empty()
            || part.candidate_id.len() > 256
            || part.sha256.len() != 64
            || !part
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(Fault::Invalid);
        }
        let bytes = BASE64_STANDARD
            .decode(&part.data)
            .map_err(|_| Fault::Invalid)?;
        if bytes.is_empty() || bytes.len() > RAW || part.offset + bytes.len() > part.total_bytes {
            return Err(Fault::Invalid);
        }
        let key = (
            part.candidate_id.clone(),
            part.sha256.clone(),
            part.total_bytes,
        );
        if self.key.get_or_insert_with(|| key.clone()) != &key {
            return Err(Fault::Protocol);
        }
        self.bytes.extend(bytes);
        if self.bytes.len() < part.total_bytes {
            return Ok(None);
        }
        self.key = None;
        let out = std::mem::take(&mut self.bytes);
        if sha(&out) != part.sha256 {
            return Err(Fault::Protocol);
        }
        Ok(Some(out))
    }
}
