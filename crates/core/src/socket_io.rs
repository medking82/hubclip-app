//! Exact socket transfers that can stop between partial reads or writes.
use crate::stop::Stop;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

// Windows shutdown on another thread may leave a socket call blocked.
#[cfg(any(windows, test))]
const CHECK_STOP: Duration = Duration::from_millis(250);

pub(crate) fn read(
    mut stream: &TcpStream,
    bytes: &mut [u8],
    timeout: Duration,
    stop: &Stop,
) -> io::Result<()> {
    check(|| !stop.is_stopped())?;
    #[cfg(unix)]
    {
        stream.set_read_timeout(Some(timeout))?;
        stream.read_exact(bytes)
    }
    #[cfg(windows)]
    {
        transfer(
            bytes.len(),
            Instant::now() + timeout,
            Some(timeout),
            CHECK_STOP,
            || !stop.is_stopped(),
            |offset, wait| {
                stream.set_read_timeout(Some(wait))?;
                stream.read(&mut bytes[offset..])
            },
        )
        .map_err(Into::into)
    }
}

pub(crate) fn write(
    mut stream: &TcpStream,
    bytes: &[u8],
    timeout: Duration,
    stop: &Stop,
) -> io::Result<()> {
    check(|| !stop.is_stopped())?;
    #[cfg(unix)]
    {
        stream.set_write_timeout(Some(timeout))?;
        stream.write_all(bytes)
    }
    #[cfg(windows)]
    {
        transfer(
            bytes.len(),
            Instant::now() + timeout,
            Some(timeout),
            CHECK_STOP,
            || !stop.is_stopped(),
            |offset, wait| {
                stream.set_write_timeout(Some(wait))?;
                stream.write(&bytes[offset..])
            },
        )
        .map_err(Into::into)
    }
}

fn check(running: impl FnOnce() -> bool) -> io::Result<()> {
    if running() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::ConnectionAborted,
            "the connection stopped",
        ))
    }
}

pub(crate) enum TransferError {
    Stopped,
    TimedOut,
    Closed,
    Socket(io::Error),
}

impl From<TransferError> for io::Error {
    fn from(error: TransferError) -> Self {
        match error {
            TransferError::Stopped => {
                io::Error::new(io::ErrorKind::ConnectionAborted, "the connection stopped")
            }
            TransferError::TimedOut => {
                io::Error::new(io::ErrorKind::TimedOut, "the connection timed out")
            }
            TransferError::Closed => {
                io::Error::new(io::ErrorKind::UnexpectedEof, "the connection closed")
            }
            TransferError::Socket(error) => error,
        }
    }
}

/// With an idle timeout, each successful step renews the deadline just as a
/// blocking socket would. A fixed deadline can bound a whole exchange.
pub(crate) fn transfer(
    len: usize,
    mut deadline: Instant,
    idle_timeout: Option<Duration>,
    poll: Duration,
    running: impl Fn() -> bool,
    mut step: impl FnMut(usize, Duration) -> io::Result<usize>,
) -> Result<(), TransferError> {
    let mut offset = 0;
    while offset < len {
        let wait = deadline.saturating_duration_since(Instant::now()).min(poll);
        if !running() {
            return Err(TransferError::Stopped);
        }
        if wait.is_zero() {
            return Err(TransferError::TimedOut);
        }
        match step(offset, wait) {
            Ok(0) => return Err(TransferError::Closed),
            Ok(n) => {
                offset += n;
                if let Some(timeout) = idle_timeout {
                    deadline = Instant::now() + timeout;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(TransferError::Socket(error)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_timeout_keeps_partial_data_and_a_stop_ends_the_transfer() {
        let mut offsets = Vec::new();
        let timeout = Duration::from_secs(3);
        let running = Cell::new(true);
        let result = transfer(
            5,
            Instant::now() + timeout,
            Some(timeout),
            CHECK_STOP,
            || running.get(),
            |offset, _| {
                offsets.push(offset);
                match offsets.len() {
                    1 => Ok(2),
                    2 => Err(io::ErrorKind::TimedOut.into()),
                    _ => {
                        running.set(false);
                        Ok(1)
                    }
                }
            },
        );
        assert_eq!(offsets, [0, 2, 2]);
        assert!(matches!(result, Err(TransferError::Stopped)));
    }
}
