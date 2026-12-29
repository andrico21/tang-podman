//! The binary: arguments, exit code, message.

#![allow(clippy::unwrap_used)]

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};
use std::thread;

fn run<S: AsRef<OsStr>>(args: &[S]) -> Output {
  Command::new(env!("CARGO_BIN_EXE_healthcheck"))
    .args(args)
    .output()
    .unwrap()
}

fn run_against(answer: &'static [u8]) -> Output {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  let handle = thread::spawn(move || {
    let (mut stream, _) = listener.accept().unwrap();
    stream.read_to_end(&mut Vec::new()).unwrap();
    stream.write_all(answer).unwrap();
  });
  let output = run(&[port.to_string()]);
  handle.join().unwrap();
  output
}

#[test]
fn healthy_is_zero_and_silent() {
  let output = run_against(b"HTTP/1.1 200 OK\r\n\r\n");
  assert_eq!(output.status.code(), Some(0));
  assert_eq!(output.stdout, Vec::<u8>::new());
  assert_eq!(output.stderr, Vec::<u8>::new());
}

#[test]
fn unhealthy_is_one_with_a_reason() {
  let output = run_against(b"HTTP/1.1 500 Internal Server Error\r\n\r\n");
  assert_eq!(output.status.code(), Some(1));
  assert_eq!(
    String::from_utf8(output.stderr).unwrap(),
    "unhealthy: tangd answered 500, expected 200\n"
  );
}

#[test]
fn closed_port_is_one() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  drop(listener);
  let output = run(&[port.to_string()]);
  assert_eq!(output.status.code(), Some(1));
  assert!(output.stderr.starts_with(b"unhealthy: cannot connect: "));
}

#[test]
fn bad_arguments_print_usage() {
  let bad: [&[&str]; 8] = [
    &[],
    &[""],
    &["0"],
    &["-1"],
    &["65536"],
    &["http"],
    &["80 80"],
    &["8080", "/keys"],
  ];
  for args in bad {
    let output = run(args);
    assert_eq!(output.status.code(), Some(1), "{args:?}");
    assert_eq!(output.stderr, b"usage: healthcheck PORT\n", "{args:?}");
  }
  let not_utf8 = run(&[OsStr::from_bytes(b"\xff")]);
  assert_eq!(not_utf8.stderr, b"usage: healthcheck PORT\n");
}
