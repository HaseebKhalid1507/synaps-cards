//! One connection of the pages lane (§7.2): its lines, its limits, and its
//! requests answered one at a time, in order.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::methods::{self, Watch};
use super::{Cfg, Counts, Shared, drain, poll2};

/// How a connection ends after the requests before the cut are answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    TooLarge,
    Overloaded,
}

/// A request's error, as the lane says it.
#[derive(Debug)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
    /// `in_ms` for a purge that waits.
    pub in_ms: Option<u64>,
    /// `committed: true`: the request's own act is committed and not
    /// finished (§1.10, rule 10). Neither done nor undone.
    pub committed: bool,
}

impl Error {
    pub fn new(code: &'static str, message: impl Into<String>) -> Error {
        Error { code, message: message.into(), in_ms: None, committed: false }
    }
}

pub fn error_line(id: &Value, code: &str, message: &str, in_ms: Option<u64>) -> String {
    line_of(id, code, message, in_ms, false)
}

fn line_of(id: &Value, code: &str, message: &str, in_ms: Option<u64>, committed: bool) -> String {
    let mut e = json!({ "code": code, "message": message });
    if let Some(ms) = in_ms {
        e["in_ms"] = json!(ms);
    }
    if committed {
        e["committed"] = json!(true);
    }
    let mut s = json!({ "id": id, "error": e }).to_string();
    s.push('\n');
    s
}

/// What a method gives: a reply now, or a `pages.wait` to park.
pub enum Answer {
    Now(Result<Value, Error>),
    Park { boot: String, seq: u64, until: Instant },
}

struct Conn<'a> {
    s: &'a Arc<Shared>,
    cfg: &'a Cfg,
    counts: &'a Counts,
    stream: UnixStream,
    wake: UnixStream,
    /// Bytes read and not answered: whole lines, then a partial one.
    buf: Vec<u8>,
    end: Option<End>,
    eof: bool,
    /// When a byte last came in or went out.
    progress: Instant,
    watch: Watch,
}

pub(super) fn serve(s: &Arc<Shared>, stream: UnixStream, cfg: &Cfg, counts: &Counts) {
    let Ok((id, wake)) = s.hub.waker() else { return };
    if stream.set_nonblocking(true).is_ok() {
        let mut c = Conn {
            s,
            cfg,
            counts,
            stream,
            wake,
            buf: Vec::new(),
            end: None,
            eof: false,
            progress: Instant::now(),
            watch: Watch::default(),
        };
        let _ = c.run();
    }
    s.hub.drop_waker(id);
}

fn ms(d: Duration) -> i32 {
    d.as_millis().min(i32::MAX as u128) as i32
}

impl Conn<'_> {
    /// Whole lines read and not answered.
    fn lines(&self) -> usize {
        self.buf.iter().filter(|b| **b == b'\n').count()
    }

    fn run(&mut self) -> io::Result<()> {
        loop {
            if self.s.hub.stopped() {
                return Ok(());
            }
            let l = &self.cfg.limits;
            if self.end.is_none() && !self.eof && self.lines() < l.pause_requests && self.buf.len() < l.pause_bytes {
                self.read_some()?;
            }
            if let Some(n) = self.buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=n).collect();
                self.answer(&line[..n])?;
                continue;
            }
            if let Some(end) = self.end {
                let (code, why) = match end {
                    End::TooLarge => ("too_large", format!("a request line over {} bytes; closed", l.request)),
                    End::Overloaded => ("overloaded", format!("over {} bytes read and not answered; closed", l.pending)),
                };
                let _ = self.write(error_line(&Value::Null, code, &why, None).as_bytes());
                return Ok(());
            }
            if self.eof {
                return Ok(());
            }
            // Nothing whole to answer: wait for bytes. A partial line is
            // work held, and has the stall's time; an idle connection waits
            // as long as its client likes.
            let timeout = if self.buf.is_empty() { -1 } else { ms(l.stall.saturating_sub(self.progress.elapsed())) };
            if !self.buf.is_empty() && timeout == 0 {
                return Ok(());
            }
            let (_, woken) = poll2(self.stream.as_raw_fd(), self.wake.as_raw_fd(), timeout);
            self.counts.polls.fetch_add(1, Ordering::SeqCst);
            if woken {
                drain(&mut self.wake);
            }
        }
    }

    /// The socket's read; a test's error first, if it set one.
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        #[cfg(test)]
        if let Some(k) = self.cfg.reads.lock().expect("reads").pop_front() {
            return Err(k.into());
        }
        self.stream.read(b)
    }

    /// One read, without waiting: what came is kept within the limits.
    fn read_some(&mut self) -> io::Result<()> {
        let l = self.cfg.limits;
        let mut b = vec![0u8; l.chunk];
        let n = match self.read(&mut b) {
            Ok(0) => {
                self.eof = true;
                return Ok(());
            }
            Ok(n) => n,
            // Nothing now, or interrupted: tried again at the next poll.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::Interrupted => return Ok(()),
            // Any other error (a reset: the client closed with replies
            // unread) ends the connection here, its requests unanswered.
            Err(e) => return Err(e),
        };
        self.counts.read.fetch_add(n, Ordering::SeqCst);
        self.progress = Instant::now();
        self.buf.extend_from_slice(&b[..n]);
        // Past what a connection may hold: the whole requests that fit are
        // kept and answered, then `overloaded` (or `too_large`, when the
        // first one not kept is over the request limit).
        if self.buf.len() > l.pending {
            let mut keep = 0;
            let mut at = 0;
            while let Some(n) = self.buf[at..].iter().position(|b| *b == b'\n') {
                if at + n + 1 > l.pending {
                    break;
                }
                at += n + 1;
                keep = at;
            }
            let first_len = self.buf[keep..].iter().position(|b| *b == b'\n').unwrap_or(self.buf.len() - keep);
            self.end = Some(if first_len > l.request { End::TooLarge } else { End::Overloaded });
            self.buf.truncate(keep);
        }
        // A line over the request limit: the ones before it are answered,
        // then `too_large`.
        let mut at = 0;
        loop {
            match self.buf[at..].iter().position(|b| *b == b'\n') {
                Some(n) if n > l.request => {
                    self.buf.truncate(at);
                    self.end = Some(End::TooLarge);
                    break;
                }
                Some(n) => at += n + 1,
                None => {
                    if self.buf.len() - at > l.request {
                        self.buf.truncate(at);
                        self.end = Some(End::TooLarge);
                    }
                    break;
                }
            }
        }
        Ok(())
    }

    /// Write a whole reply, or close after the stall with no progress.
    fn write(&mut self, mut b: &[u8]) -> io::Result<()> {
        let stall = self.cfg.limits.stall;
        let mut last = Instant::now();
        while !b.is_empty() {
            match self.stream.write(b) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    b = &b[n..];
                    last = Instant::now();
                    self.progress = last;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::Interrupted => {
                    let left = stall.saturating_sub(last.elapsed());
                    if left.is_zero() || self.s.hub.stopped() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    let mut p = libc::pollfd { fd: self.stream.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
                    // SAFETY: one pollfd.
                    unsafe { libc::poll(&mut p, 1, ms(left).min(1000)) };
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn answer(&mut self, line: &[u8]) -> io::Result<()> {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(());
        }
        let (id, answer) = match envelope(line) {
            Err((id, e)) => (id, Answer::Now(Err(e))),
            Ok((id, method, params)) => {
                let a = methods::call(self.s, self.cfg, &mut self.watch, &method, params);
                (id, a)
            }
        };
        let r = match answer {
            Answer::Now(r) => r,
            Answer::Park { boot, seq, until } => self.park(&boot, seq, until),
        };
        let mut out = match r {
            Ok(v) => {
                let mut s = json!({ "id": id, "result": v }).to_string();
                if s.len() > self.cfg.limits.reply {
                    s = error_line(&id, "too_large", &format!("the reply is over {} bytes", self.cfg.limits.reply), None);
                    s.pop();
                }
                s
            }
            Err(e) => {
                let mut s = line_of(&id, e.code, &e.message, e.in_ms, e.committed);
                s.pop();
                s
            }
        };
        out.push('\n');
        self.write(out.as_bytes())
    }

    /// A parked `pages.wait`: answered when something changed after `seq`,
    /// at its timeout, when another request (any byte) arrives on this
    /// connection, or when the lane stops.
    fn park(&mut self, boot: &str, seq: u64, until: Instant) -> Result<Value, Error> {
        loop {
            if let Some(v) = methods::waited(self.s, boot, seq, false)? {
                return Ok(v);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || self.s.hub.stopped() || !self.buf.is_empty() || self.eof {
                return methods::waited(self.s, boot, seq, true).map(|v| v.expect("forced"));
            }
            let (ready, woken) = poll2(self.stream.as_raw_fd(), self.wake.as_raw_fd(), ms(left).max(1));
            self.counts.polls.fetch_add(1, Ordering::SeqCst);
            if woken {
                drain(&mut self.wake);
            }
            if ready {
                return methods::waited(self.s, boot, seq, true).map(|v| v.expect("forced"));
            }
        }
    }
}

/// The envelope, in the dash's order: the line (UTF-8, JSON, an object),
/// `id`, the top-level keys, `method`, `params`.
/// A request's id, method and params.
type Request = (Value, String, Map<String, Value>);

fn envelope(line: &[u8]) -> Result<Request, (Value, Error)> {
    let bad = |m: &str| (Value::Null, Error::new("bad_request", m));
    let text = std::str::from_utf8(line).map_err(|_| bad("the line isn't UTF-8"))?;
    let v: Value = serde_json::from_str(text).map_err(|_| bad("the line isn't JSON"))?;
    let Value::Object(mut m) = v else { return Err(bad("the line isn't an object")) };
    let id = match m.remove("id") {
        Some(Value::String(s)) if (1..=128).contains(&s.chars().count()) => Value::String(s),
        Some(Value::Number(n)) if n.is_i64() || n.is_u64() => Value::Number(n),
        _ => return Err(bad("id: a string of 1 to 128 characters, or an integer")),
    };
    let with_id = |m: &str| (id.clone(), Error::new("bad_request", m));
    if let Some(k) = m.keys().find(|k| *k != "method" && *k != "params") {
        return Err(with_id(&format!("unknown key {k}")));
    }
    let Some(Value::String(method)) = m.remove("method") else { return Err(with_id("method: a string")) };
    let params = match m.remove("params") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(p)) => p,
        Some(_) => return Err(with_id("params: an object")),
    };
    Ok((id, method, params))
}
