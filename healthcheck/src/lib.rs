//! One `GET /adv` against tangd. It answers 200 only if the port is open, the keys are
//! readable and signing works.

use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub const REQUEST: &[u8] = b"GET /adv HTTP/1.1\r\n\r\n";

/// A real answer is a few kilobytes.
pub const MAX_RESPONSE: usize = 1024 * 1024;

#[derive(Debug)]
pub enum Error {
  Connect(io::Error),
  Io(io::Error),
  Timeout,
  TooLarge,
  NotHttp,
  Status(u16),
}

impl fmt::Display for Error {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Connect(e) => write!(f, "cannot connect: {e}"),
      Self::Io(e) => write!(f, "connection broken: {e}"),
      Self::Timeout => write!(f, "no complete answer in time"),
      Self::TooLarge => write!(f, "answer is larger than {MAX_RESPONSE} bytes"),
      Self::NotHttp => write!(f, "answer is not HTTP"),
      Self::Status(code) => write!(f, "tangd answered {code}, expected 200"),
    }
  }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
  fn from(e: io::Error) -> Self {
    match e.kind() {
      // a socket timeout is WouldBlock on Linux
      ErrorKind::WouldBlock | ErrorKind::TimedOut => Self::Timeout,
      _ => Self::Io(e),
    }
  }
}

/// Succeeds if the server at `addr` answers 200 and finishes the answer within `timeout`.
///
/// # Errors
/// Any other outcome, see [`Error`].
pub fn check(addr: SocketAddr, timeout: Duration) -> Result<(), Error> {
  let deadline = Instant::now() + timeout;

  // Not connect_timeout(): it needs ioctl(), which seccomp.json forbids. On loopback the
  // kernel accepts or refuses at once.
  let mut stream = TcpStream::connect(addr).map_err(Error::Connect)?;
  stream.set_write_timeout(Some(remaining(deadline)?))?;
  stream.write_all(REQUEST)?;
  // tangd closes the connection after this request, so the answer ends with EOF
  stream.shutdown(Shutdown::Write)?;

  match status(&read_answer(&mut stream, deadline)?) {
    Some(200) => Ok(()),
    Some(code) => Err(Error::Status(code)),
    None => Err(Error::NotHttp),
  }
}

/// Reads to the end: tangd logs an error if the client leaves early.
fn read_answer(stream: &mut TcpStream, deadline: Instant) -> Result<Vec<u8>, Error> {
  let mut answer = Vec::new();
  let mut buf = [0; 4096];
  loop {
    // the timeout is for the whole answer, not for each read
    stream.set_read_timeout(Some(remaining(deadline)?))?;
    match stream.read(&mut buf) {
      Ok(0) => return Ok(answer),
      Ok(n) => answer.extend(buf.iter().take(n)),
      Err(e) if e.kind() == ErrorKind::Interrupted => {}
      Err(e) => return Err(e.into()),
    }
    if answer.len() > MAX_RESPONSE {
      return Err(Error::TooLarge);
    }
  }
}

fn remaining(deadline: Instant) -> Result<Duration, Error> {
  match deadline.saturating_duration_since(Instant::now()) {
    Duration::ZERO => Err(Error::Timeout),
    left => Ok(left),
  }
}

/// Status code from `HTTP/1.x NNN ...`.
fn status(answer: &[u8]) -> Option<u16> {
  let rest = answer
    .strip_prefix(b"HTTP/1.1 ")
    .or_else(|| answer.strip_prefix(b"HTTP/1.0 "))?;
  let (code, rest) = rest.split_at_checked(3)?;
  if !code.iter().all(u8::is_ascii_digit) || !matches!(rest.first(), Some(b' ' | b'\r')) {
    return None;
  }
  std::str::from_utf8(code).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn status_is_parsed() {
    assert_eq!(status(b"HTTP/1.1 200 OK\r\n\r\n"), Some(200));
    assert_eq!(status(b"HTTP/1.0 200 OK\r\n\r\n"), Some(200));
    assert_eq!(status(b"HTTP/1.1 200\r\n\r\n"), Some(200));
    assert_eq!(status(b"HTTP/1.1 500 Internal Server Error\r\n"), Some(500));
    assert_eq!(status(b"HTTP/1.1 404 "), Some(404));
  }

  #[test]
  fn malformed_status_is_rejected() {
    for bad in [
      &b""[..],
      b"H",
      b"HTTP/1.1 ",
      b"HTTP/1.1 20",
      b"HTTP/1.1 200",
      b"HTTP/1.1 2000 OK",
      b"HTTP/1.1 20x OK",
      b"HTTP/1.1 +20 OK",
      b"HTTP/1.1  200 OK",
      b"HTTP/2 200 OK",
      b"http/1.1 200 OK",
      b" HTTP/1.1 200 OK",
      b"\xff\xfe\x00",
      b"HTTP/1.1 \xff\xff\xff OK",
    ] {
      assert_eq!(status(bad), None, "{:?}", String::from_utf8_lossy(bad));
    }
  }

  #[test]
  fn socket_timeouts_are_reported_as_timeout() {
    for kind in [ErrorKind::WouldBlock, ErrorKind::TimedOut] {
      assert!(matches!(Error::from(io::Error::from(kind)), Error::Timeout));
    }
    let reset = io::Error::from(ErrorKind::ConnectionReset);
    assert!(matches!(Error::from(reset), Error::Io(_)));
  }

  #[test]
  fn passed_deadline_is_a_timeout() {
    assert!(matches!(remaining(Instant::now()), Err(Error::Timeout)));
    assert!(remaining(Instant::now() + Duration::from_secs(5)).is_ok());
  }
}
