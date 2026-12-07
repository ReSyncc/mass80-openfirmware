//! A fake ESP32-P4 ROM downloader (and the flasher stub it becomes) on the master end of a pseudo-terminal, for
//! `tests/espflash_pty.rs`: SLIP framing; SYNC, READ_REG / WRITE_REG (the eFuse MAC and revision words, the LP_WDT
//! registers, the SPI flash-ID registers), GET_SECURITY_INFO, MEM_BEGIN / MEM_DATA / MEM_END and the stub's `OHAI`,
//! SPI_ATTACH, SPI_SET_PARAMS, FLASH_BEGIN / FLASH_DATA / FLASH_END, FLASH_DEFL_BEGIN / DATA / END (zlib), SPI_FLASH_MD5,
//! the stub's READ_FLASH; an 8 MB NOR flash (erase to 0xFF by 4 KiB sectors, a write can only clear bits). The reset
//! lines cannot be seen on a pseudo-terminal: the peer resets on the connector's simulated lines (`PtyLines`).
//!
//! Written from the esptool serial-protocol documentation and espflash 4.7.0's encoder (`src/command.rs`) and decoder
//! (`src/connection/mod.rs`); it is a model of the ROM, not the ROM.
#![allow(dead_code)]

use m80_flash::fake::PtyLines;
use m80_flash::lp_wdt;
use serialport::TTYPort;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const EFUSE_BLOCK1: u32 = 0x5012_D044;
pub const SPI_CMD: u32 = 0x5008_D000;
pub const SPI_W0: u32 = 0x5008_D058;
/// JEDEC id the flash answers: manufacturer 0x85, device 0x2017 (8 MB), as the unit's (`tools/hw` read "85-2017").
pub const FLASH_ID: u32 = 0x0017_2085;

#[derive(Debug, Clone)]
pub struct Config {
    pub flash: Vec<u8>,
    pub mac: [u8; 6],
    /// (major, minor); None: the eFuse word that holds it cannot be read (the ROM answers an error).
    pub revision: Option<(u32, u32)>,
    pub chip_id: u32,
    pub security_flags: u32,
    pub flash_crypt_cnt: u8,
    /// Whether the ROM answers SYNC.
    pub sync: bool,
    /// The RTC watchdog (armed by the firmware before the reset) resets the chip out of the downloader this long
    /// after the reset into it, unless it is switched off.
    pub wdt_fires_after: Option<Duration>,
    /// The first flash write over this address programs that byte inverted (a rewrite programs it right).
    pub bad_write_at: Option<u32>,
}

impl Config {
    pub fn unit(flash: Vec<u8>, mac: [u8; 6]) -> Config {
        Config {
            flash,
            mac,
            revision: Some((1, 3)),
            chip_id: 18,
            security_flags: 0,
            flash_crypt_cnt: 0,
            sync: true,
            wdt_fires_after: None,
            bad_write_at: None,
        }
    }
}

/// One command the peer received: its opcode and a summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub op: u8,
    pub what: String,
}

#[derive(Debug)]
pub struct State {
    pub cfg: Config,
    pub flash: Vec<u8>,
    pub regs: HashMap<u32, u32>,
    pub log: Vec<Cmd>,
    pub in_downloader: bool,
    pub stub: bool,
    pub reset_at: Option<Instant>,
    pub wdt_on: bool,
    pub wdt_unlocked: bool,
    pub swd_unlocked: bool,
    pub swd_auto_feed: bool,
    pub wdt_fired: bool,
    pub hard_resets: usize,
    /// RAM written by MEM_DATA: (address, bytes) per MEM_BEGIN.
    pub mem: Vec<(u32, Vec<u8>)>,
    pub mem_entry: Option<u32>,
    /// FLASH_* / FLASH_DEFL_* writes: (offset, size) per begin.
    pub flash_begins: Vec<(u32, u32)>,
    pub erases: Vec<(u32, u32)>,
    write: Option<Writing>,
    lines_seen: usize,
}

#[derive(Debug)]
struct Writing {
    offset: u32,
    block_size: u32,
    /// FLASH_DEFL_*: the compressed stream so far (inflated at FLASH_DEFL_END).
    deflate: Option<Vec<u8>>,
}

pub struct Peer {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Peer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Peer")
    }
}

impl Peer {
    pub fn spawn(master: TTYPort, lines: PtyLines, cfg: Config) -> Peer {
        let state = Arc::new(Mutex::new(State {
            flash: cfg.flash.clone(),
            cfg,
            regs: HashMap::new(),
            log: vec![],
            in_downloader: false,
            stub: false,
            reset_at: None,
            wdt_on: true,
            wdt_unlocked: false,
            swd_unlocked: false,
            swd_auto_feed: false,
            wdt_fired: false,
            hard_resets: 0,
            mem: vec![],
            mem_entry: None,
            flash_begins: vec![],
            erases: vec![],
            write: None,
            lines_seen: 0,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (state, stop) = (state.clone(), stop.clone());
            std::thread::spawn(move || run(master, lines, state, stop))
        };
        Peer {
            state,
            stop,
            thread: Some(thread),
        }
    }
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn slip(frame: &[u8]) -> Vec<u8> {
    let mut out = vec![0xC0];
    for &b in frame {
        match b {
            0xC0 => out.extend_from_slice(&[0xDB, 0xDC]),
            0xDB => out.extend_from_slice(&[0xDB, 0xDD]),
            _ => out.push(b),
        }
    }
    out.push(0xC0);
    out
}

/// The port and a SLIP decoder over it.
struct Wire {
    port: TTYPort,
    buf: std::collections::VecDeque<u8>,
    frame: Vec<u8>,
    in_frame: bool,
    esc: bool,
}

impl Wire {
    fn send(&mut self, frame: &[u8]) {
        // No flush: TTYPort's flush is tcdrain(3), which on the master end waits for the host to read, while the
        // host may sit in its own tcdrain waiting for the peer to read: both would wait for ever.
        let bytes = slip(frame);
        let mut sent = 0;
        let until = Instant::now() + Duration::from_secs(5);
        while sent < bytes.len() && Instant::now() < until {
            match self.port.write(&bytes[sent..]) {
                Ok(n) => sent += n,
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }
    /// The next complete frame, or None after `wait` without one.
    fn frame(&mut self, wait: Duration, stop: &AtomicBool) -> Option<Vec<u8>> {
        let until = Instant::now() + wait;
        loop {
            while let Some(b) = self.buf.pop_front() {
                if !self.in_frame {
                    if b == 0xC0 {
                        self.in_frame = true;
                        self.frame.clear();
                    }
                    continue;
                }
                if self.esc {
                    self.esc = false;
                    self.frame.push(match b {
                        0xDC => 0xC0,
                        0xDD => 0xDB,
                        other => other,
                    });
                    continue;
                }
                match b {
                    0xDB => self.esc = true,
                    0xC0 if self.frame.is_empty() => {}
                    0xC0 => {
                        self.in_frame = false;
                        return Some(std::mem::take(&mut self.frame));
                    }
                    other => self.frame.push(other),
                }
            }
            if Instant::now() >= until || stop.load(Ordering::SeqCst) {
                return None;
            }
            let mut tmp = [0u8; 4096];
            match self.port.read(&mut tmp) {
                Ok(0) => {}
                Ok(n) => self.buf.extend(&tmp[..n]),
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn run(port: TTYPort, lines: PtyLines, state: Arc<Mutex<State>>, stop: Arc<AtomicBool>) {
    let mut port = port;
    let _ = serialport::SerialPort::set_timeout(&mut port, Duration::from_millis(5));
    let mut wire = Wire {
        port,
        buf: Default::default(),
        frame: vec![],
        in_frame: false,
        esc: false,
    };
    while !stop.load(Ordering::SeqCst) {
        let frame = wire.frame(Duration::from_millis(20), &stop);
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        // the simulated lines
        let events = lines.events();
        for e in &events[s.lines_seen..] {
            match *e {
                "reset_into_downloader" => {
                    s.in_downloader = true;
                    s.stub = false;
                    s.reset_at = Some(Instant::now());
                    s.wdt_fired = false;
                }
                "hard_reset" => {
                    s.in_downloader = false;
                    s.stub = false;
                    s.hard_resets += 1;
                }
                _ => {}
            }
        }
        s.lines_seen = events.len();
        // the RTC watchdog the firmware armed survives the USB-JTAG reset
        if let (Some(d), Some(at)) = (s.cfg.wdt_fires_after, s.reset_at) {
            if s.in_downloader && s.wdt_on && at.elapsed() >= d {
                s.in_downloader = false;
                s.wdt_fired = true;
            }
        }
        let Some(frame) = frame else { continue };
        if !s.in_downloader || frame.len() < 8 || frame[0] != 0 {
            continue; // the app runs (or a reset is needed): nothing answers
        }
        let op = frame[1];
        let size = u16::from_le_bytes([frame[2], frame[3]]) as usize;
        let checksum = u32_at(&frame, 4);
        let data = frame[8..8 + size.min(frame.len() - 8)].to_vec();
        handle(&mut s, &mut wire, &stop, op, checksum, &data);
    }
}

fn respond(s: &State, wire: &mut Wire, op: u8, value: u32, payload: &[u8], status: u8) {
    let status_bytes: &[u8] = if s.stub {
        &[status, 0]
    } else {
        &[status, 0, 0, 0]
    };
    let mut f = vec![0x01, op];
    f.extend_from_slice(&((payload.len() + status_bytes.len()) as u16).to_le_bytes());
    f.extend_from_slice(&value.to_le_bytes());
    f.extend_from_slice(payload);
    f.extend_from_slice(status_bytes);
    wire.send(&f);
}

fn reg(s: &State, addr: u32) -> Option<u32> {
    let m = s.cfg.mac;
    match addr {
        a if a == EFUSE_BLOCK1 => Some(u32::from_be_bytes([m[2], m[3], m[4], m[5]])),
        a if a == EFUSE_BLOCK1 + 4 => Some(u32::from(u16::from_be_bytes([m[0], m[1]]))),
        a if a == EFUSE_BLOCK1 + 8 => s.cfg.revision.map(|(major, minor)| {
            (minor & 0xF) | ((major & 0x3) << 4) | (((major >> 2) & 1) << 23)
        }),
        a => Some(s.regs.get(&a).copied().unwrap_or(0)),
    }
}

fn erase(s: &mut State, offset: u32, size: u32) {
    let start = (offset as usize / 0x1000) * 0x1000;
    let end = (offset as usize + size as usize).div_ceil(0x1000) * 0x1000;
    s.flash[start..end].fill(0xFF);
    s.erases.push((start as u32, (end - start) as u32));
}

/// A NOR write: bits only go from 1 to 0.
fn program(s: &mut State, at: u32, data: &[u8]) {
    let bad = s.cfg.bad_write_at.take();
    for (i, b) in data.iter().enumerate() {
        let a = at as usize + i;
        let b = if bad == Some(a as u32) { !*b } else { *b };
        s.flash[a] &= b;
    }
    if let Some(b) = bad {
        if !(at..at + data.len() as u32).contains(&b) {
            s.cfg.bad_write_at = Some(b);
        }
    }
}

fn handle(s: &mut State, wire: &mut Wire, stop: &AtomicBool, op: u8, checksum: u32, data: &[u8]) {
    let w = |at: usize| u32_at(data, at);
    let log = |s: &mut State, what: String| {
        if std::env::var_os("ROM_PEER_TRACE").is_some() {
            eprintln!("peer: {what}");
        }
        s.log.push(Cmd { op, what })
    };
    match op {
        0x08 => {
            log(s, "SYNC".into());
            if s.cfg.sync {
                for _ in 0..8 {
                    respond(s, wire, op, 0, &[], 0);
                }
            }
        }
        0x0A => {
            let addr = w(0);
            log(s, format!("READ_REG 0x{addr:08x}"));
            match reg(s, addr) {
                Some(v) => respond(s, wire, op, v, &[], 0),
                None => respond(s, wire, op, 0, &[], 1),
            }
        }
        0x09 => {
            let (addr, value, mask) = (w(0), w(4), w(8));
            log(s, format!("WRITE_REG 0x{addr:08x} 0x{value:08x}"));
            let old = s.regs.get(&addr).copied().unwrap_or(0);
            let mut new = (old & !mask) | (value & mask);
            match addr {
                lp_wdt::WPROTECT => s.wdt_unlocked = new == lp_wdt::WKEY,
                lp_wdt::CONFIG0 if s.wdt_unlocked => s.wdt_on = new & (1 << 31) != 0,
                lp_wdt::SWD_WPROTECT => s.swd_unlocked = new == lp_wdt::WKEY,
                lp_wdt::SWD_CONFIG if s.swd_unlocked => {
                    s.swd_auto_feed = new & lp_wdt::SWD_AUTO_FEED_EN != 0
                }
                SPI_CMD if new & (1 << 18) != 0 => {
                    s.regs.insert(SPI_W0, FLASH_ID); // the flash's answer to 0x9F
                    new &= !(1 << 18); // done at once
                }
                _ => {}
            }
            s.regs.insert(addr, new);
            respond(s, wire, op, 0, &[], 0);
        }
        0x14 => {
            log(s, "GET_SECURITY_INFO".into());
            let mut p = s.cfg.security_flags.to_le_bytes().to_vec();
            p.push(s.cfg.flash_crypt_cnt);
            p.extend_from_slice(&[0; 7]);
            p.extend_from_slice(&s.cfg.chip_id.to_le_bytes());
            p.extend_from_slice(&0u32.to_le_bytes());
            respond(s, wire, op, 0, &p, 0);
        }
        0x05 => {
            log(s, format!("MEM_BEGIN 0x{:08x} 0x{:x}", w(12), w(0)));
            s.mem.push((w(12), vec![]));
            respond(s, wire, op, 0, &[], 0);
        }
        0x07 => {
            let len = w(0) as usize;
            let block = &data[16..16 + len];
            let ok = u32::from(block.iter().fold(0xEFu8, |a, b| a ^ b)) == checksum;
            log(s, format!("MEM_DATA seq {} 0x{len:x}", w(4)));
            if let Some((_, m)) = s.mem.last_mut() {
                m.extend_from_slice(block);
            }
            respond(s, wire, op, 0, &[], if ok { 0 } else { 1 });
        }
        0x06 => {
            let (no_entry, entry) = (w(0), w(4));
            log(s, format!("MEM_END entry 0x{entry:08x}"));
            respond(s, wire, op, 0, &[], 0);
            if no_entry == 0 {
                s.mem_entry = Some(entry);
                s.stub = true;
                wire.send(b"OHAI");
            }
        }
        0x0D => {
            log(s, "SPI_ATTACH".into());
            respond(s, wire, op, 0, &[], 0);
        }
        0x0B => {
            log(s, format!("SPI_SET_PARAMS size 0x{:x}", w(4)));
            respond(s, wire, op, 0, &[], 0);
        }
        0x13 => {
            let (offset, size) = (w(0), w(4));
            log(s, format!("SPI_FLASH_MD5 0x{offset:x} 0x{size:x}"));
            use md5::Digest;
            let d: [u8; 16] =
                md5::Md5::digest(&s.flash[offset as usize..(offset + size) as usize]).into();
            if s.stub {
                respond(s, wire, op, 0, &d, 0);
            } else {
                let ascii: String = d.iter().map(|b| format!("{b:02x}")).collect();
                respond(s, wire, op, 0, ascii.as_bytes(), 0);
            }
        }
        0x02 | 0x10 => {
            let (size, block_size, offset) = (w(0), w(8), w(12));
            let deflate = op == 0x10;
            log(
                s,
                format!(
                    "{} 0x{offset:x} 0x{size:x}",
                    if deflate {
                        "FLASH_DEFL_BEGIN"
                    } else {
                        "FLASH_BEGIN"
                    }
                ),
            );
            s.flash_begins.push((offset, size));
            erase(s, offset, size);
            s.write = Some(Writing {
                offset,
                block_size,
                deflate: deflate.then(Vec::new),
            });
            respond(s, wire, op, 0, &[], 0);
        }
        0x03 | 0x11 => {
            let (len, seq) = (w(0) as usize, w(4));
            let block = data[16..16 + len].to_vec();
            let ok = u32::from(block.iter().fold(0xEFu8, |a, b| a ^ b)) == checksum;
            log(
                s,
                format!(
                    "{} seq {seq} 0x{len:x}",
                    if op == 0x11 {
                        "FLASH_DEFL_DATA"
                    } else {
                        "FLASH_DATA"
                    }
                ),
            );
            let Some(mut wr) = s.write.take() else {
                respond(s, wire, op, 0, &[], 1);
                return;
            };
            match wr.deflate.as_mut() {
                Some(z) => z.extend_from_slice(&block),
                None => {
                    let at = wr.offset + seq * wr.block_size;
                    program(s, at, &block);
                }
            }
            s.write = Some(wr);
            respond(s, wire, op, 0, &[], if ok { 0 } else { 1 });
        }
        0x04 | 0x12 => {
            log(
                s,
                if op == 0x12 {
                    "FLASH_DEFL_END".into()
                } else {
                    "FLASH_END".into()
                },
            );
            if let Some(Writing {
                offset,
                deflate: Some(z),
                ..
            }) = s.write.take()
            {
                let mut out = vec![];
                let ok = flate2::read::ZlibDecoder::new(&z[..])
                    .read_to_end(&mut out)
                    .is_ok();
                program(s, offset, &out);
                respond(s, wire, op, 0, &[], if ok { 0 } else { 1 });
                return;
            }
            respond(s, wire, op, 0, &[], 0);
        }
        0xD2 => {
            let (offset, size, block_size) = (w(0), w(4), w(8));
            log(s, format!("READ_FLASH 0x{offset:x} 0x{size:x}"));
            if !s.stub {
                respond(s, wire, op, 0, &[], 1);
                return;
            }
            respond(s, wire, op, 0, &[], 0);
            let all = s.flash[offset as usize..(offset + size) as usize].to_vec();
            let mut sent = 0usize;
            while sent < all.len() {
                let n = (all.len() - sent).min(block_size as usize);
                wire.send(&all[sent..sent + n]);
                sent += n;
                // the host acknowledges the bytes it has
                match wire.frame(Duration::from_secs(3), stop) {
                    Some(ack) if ack.len() == 4 && u32_at(&ack, 0) as usize == sent => {}
                    _ => return,
                }
            }
            use md5::Digest;
            let d: [u8; 16] = md5::Md5::digest(&all).into();
            wire.send(&d);
        }
        0xD0 | 0xD1 => {
            log(s, "ERASE (never sent by the guard)".into());
            respond(s, wire, op, 0, &[], 1);
        }
        other => {
            log(s, format!("unknown 0x{other:02x}"));
            respond(s, wire, op, 0, &[], 1);
        }
    }
}
