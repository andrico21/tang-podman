//! The library against fake servers on loopback.

#![allow(clippy::unwrap_used, clippy::panic)]

use healthcheck::{Error, MAX_RESPONSE, REQUEST, check};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(10);
const SHORT: Duration = Duration::from_millis(300);
/// How long a stuck server stays silent, far beyond SHORT even on a busy build machine.
const HOLD: Duration = Duration::from_secs(4);

/// Accepts one connection, reads the request to EOF and hands both to `reply`.
fn server<T: Send + 'static>(
  reply: impl FnOnce(TcpStream, Vec<u8>) -> T + Send + 'static,
) -> (SocketAddr, JoinHandle<T>) {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let addr = listener.local_addr().unwrap();
  let handle = thread::spawn(move || {
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = Vec::new();
    stream.read_to_end(&mut request).unwrap();
    reply(stream, request)
  });
  (addr, handle)
}

fn answer(bytes: &'static [u8]) -> Result<(), Error> {
  let (addr, handle) = server(move |mut s, _| s.write_all(bytes).unwrap());
  let result = check(addr, LONG);
  handle.join().unwrap();
  result
}

#[test]
fn ok_answer_is_healthy() {
  assert!(answer(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").is_ok());
}

#[test]
fn request_is_get_adv_followed_by_eof() {
  let (addr, handle) = server(|mut s, request| {
    s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    request
  });
  check(addr, LONG).unwrap();
  assert_eq!(handle.join().unwrap(), REQUEST);
}

#[test]
fn other_statuses_are_unhealthy() {
  assert!(matches!(
    answer(b"HTTP/1.1 500 Internal Server Error\r\n\r\n"),
    Err(Error::Status(500))
  ));
  assert!(matches!(
    answer(b"HTTP/1.1 404 Not Found\r\n\r\n"),
    Err(Error::Status(404))
  ));
  assert!(matches!(
    answer(b"HTTP/1.1 204 No Content\r\n\r\n"),
    Err(Error::Status(204))
  ));
}

#[test]
fn garbage_and_empty_answers_are_unhealthy() {
  for bytes in [
    &b""[..],
    b"HTTP/1.1 20",
    b"SSH-2.0-OpenSSH_10.0\r\n",
    b"\0\xff\0\xff",
  ] {
    assert!(matches!(answer(bytes), Err(Error::NotHttp)), "{bytes:?}");
  }
}

#[test]
fn answer_may_come_in_pieces() {
  let (addr, handle) = server(|mut s, _| {
    s.set_nodelay(true).unwrap();
    for byte in b"HTTP/1.1 200 OK\r\n\r\n" {
      s.write_all(&[*byte]).unwrap();
      thread::sleep(Duration::from_millis(2));
    }
  });
  assert!(check(addr, LONG).is_ok());
  handle.join().unwrap();
}

#[test]
fn answer_is_read_to_the_end() {
  // larger than the socket buffers: write_all() fails if the client leaves early
  let (addr, handle) = server(|mut s, _| {
    s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    s.write_all(&vec![b'x'; MAX_RESPONSE - 100])
  });
  assert!(check(addr, LONG).is_ok());
  handle.join().unwrap().unwrap();
}

#[test]
fn endless_answer_is_cut_off() {
  let (addr, handle) = server(|mut s, _| {
    s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    let chunk = vec![b'x'; 65536];
    while s.write_all(&chunk).is_ok() {}
  });
  assert!(matches!(check(addr, LONG), Err(Error::TooLarge)));
  handle.join().unwrap();
}

#[test]
fn closed_port_is_unhealthy() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let addr = listener.local_addr().unwrap();
  drop(listener);
  match check(addr, LONG) {
    Err(Error::Connect(e)) => assert_eq!(e.kind(), ErrorKind::ConnectionRefused),
    other => panic!("{other:?}"),
  }
}

#[test]
fn silent_server_times_out() {
  let (addr, handle) = server(|s, _| {
    thread::sleep(HOLD);
    drop(s);
  });
  let start = Instant::now();
  assert!(matches!(check(addr, SHORT), Err(Error::Timeout)));
  assert!(start.elapsed() >= SHORT);
  assert!(start.elapsed() < HOLD);
  handle.join().unwrap();
}

#[test]
fn listener_that_never_accepts_times_out() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let result = check(listener.local_addr().unwrap(), SHORT);
  assert!(matches!(result, Err(Error::Timeout)));
}

#[test]
fn slow_drip_cannot_extend_the_timeout() {
  let (addr, handle) = server(|mut s, _| {
    s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    while s.write_all(b"x").is_ok() {
      thread::sleep(Duration::from_millis(20));
    }
  });
  let start = Instant::now();
  assert!(matches!(check(addr, SHORT), Err(Error::Timeout)));
  assert!(start.elapsed() < HOLD);
  handle.join().unwrap();
}

#[test]
fn unfinished_answer_is_unhealthy_even_with_200() {
  let (addr, handle) = server(|mut s, _| {
    s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    thread::sleep(HOLD);
  });
  assert!(matches!(check(addr, SHORT), Err(Error::Timeout)));
  handle.join().unwrap();
}

#[test]
fn reset_connection_is_unhealthy() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let addr = listener.local_addr().unwrap();
  // closing with unread data makes the kernel send RST
  let handle = thread::spawn(move || {
    let (stream, _) = listener.accept().unwrap();
    let mut first = [0];
    stream.peek(&mut first).unwrap();
    drop(stream);
  });
  assert!(check(addr, LONG).is_err());
  handle.join().unwrap();
}

#[test]
fn zero_timeout_is_a_timeout() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let result = check(listener.local_addr().unwrap(), Duration::ZERO);
  assert!(matches!(result, Err(Error::Timeout)));
}

#[test]
fn errors_are_readable() {
  assert_eq!(
    Error::Status(500).to_string(),
    "tangd answered 500, expected 200"
  );
  assert_eq!(Error::Timeout.to_string(), "no complete answer in time");
  assert_eq!(Error::NotHttp.to_string(), "answer is not HTTP");
  assert_eq!(
    Error::TooLarge.to_string(),
    "answer is larger than 1048576 bytes"
  );
}
