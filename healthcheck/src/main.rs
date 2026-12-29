use std::env;
use std::net::{Ipv4Addr, SocketAddr};
use std::process::ExitCode;
use std::time::Duration;

/// Shorter than HEALTHCHECK --timeout, so the reason gets into the log.
const TIMEOUT: Duration = Duration::from_secs(8);

fn main() -> ExitCode {
  let Some(port) = port(env::args_os().skip(1)) else {
    eprintln!("usage: healthcheck PORT");
    return ExitCode::FAILURE;
  };
  match healthcheck::check(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), TIMEOUT) {
    Ok(()) => ExitCode::SUCCESS,
    Err(e) => {
      eprintln!("unhealthy: {e}");
      ExitCode::FAILURE
    }
  }
}

/// Exactly one argument, 1-65535.
fn port(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<u16> {
  let port = args.next()?.to_str()?.parse().ok()?;
  (port != 0 && args.next().is_none()).then_some(port)
}
