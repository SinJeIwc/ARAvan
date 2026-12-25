//! Messages on a stream: the length as `u32`, little-endian, then the bytes.

use std::ops::Range;
use std::time::{Duration, Instant};

use iroh::endpoint::{ReadExactError, RecvStream, SendStream};
use tokio::time::{sleep, timeout};

use super::SessionEnd;

pub(crate) async fn write(send: &mut SendStream, bytes: &[u8]) -> Result<(), SessionEnd> {
    let now = Instant::now();
    write_over(send, bytes, now..now).await
}

/// So much at once, or we would do nothing but wake up.
const SLICE: Duration = Duration::from_millis(3);

/// Like [`write`], but little by little during that time, so that others can
/// go in between.
pub(crate) async fn write_over(
    send: &mut SendStream,
    bytes: &[u8],
    time: Range<Instant>,
) -> Result<(), SessionEnd> {
    let len = u32::try_from(bytes.len()).map_err(|_| SessionEnd::BadPeer("too large"))?;
    send.write_all(&len.to_le_bytes())
        .await
        .map_err(SessionEnd::network)?;
    let mut done = 0;
    loop {
        let due = due(bytes.len(), &time, Instant::now()).max(done);
        send.write_all(&bytes[done..due])
            .await
            .map_err(SessionEnd::network)?;
        done = due;
        if done == bytes.len() {
            return Ok(());
        }
        sleep(SLICE).await;
    }
}

/// How much of `len` should have gone by now.
fn due(len: usize, time: &Range<Instant>, now: Instant) -> usize {
    let soon = now + SLICE;
    if soon >= time.end {
        return len;
    }
    let share = soon.saturating_duration_since(time.start);
    (len as f64 * share.div_duration_f64(time.end - time.start)) as usize
}

/// `None` at the end of the stream. The length is checked before anything is
/// read or allocated.
pub(crate) async fn read(recv: &mut RecvStream, max: usize) -> Result<Option<Vec<u8>>, SessionEnd> {
    let Some(len) = length(recv, max).await? else {
        return Ok(None);
    };
    let mut bytes = vec![0; len];
    recv.read_exact(&mut bytes)
        .await
        .map_err(SessionEnd::network)?;
    Ok(Some(bytes))
}

/// For large answers. There is no limit on the whole, but something has to
/// come before `patience` runs out.
pub(crate) async fn read_slowly(
    recv: &mut RecvStream,
    max: usize,
    patience: Duration,
) -> Result<Option<Vec<u8>>, SessionEnd> {
    let silent = |_| SessionEnd::Silent;
    let len = timeout(patience, length(recv, max)).await;
    let Some(len) = len.map_err(silent)?? else {
        return Ok(None);
    };
    let mut bytes = vec![0; len];
    let mut filled = 0;
    while filled < len {
        let read = timeout(patience, recv.read(&mut bytes[filled..])).await;
        let read = read.map_err(silent)?.map_err(SessionEnd::network)?;
        filled += read.ok_or(SessionEnd::Closed)?;
    }
    Ok(Some(bytes))
}

async fn length(recv: &mut RecvStream, max: usize) -> Result<Option<usize>, SessionEnd> {
    let mut len = [0; 4];
    match recv.read_exact(&mut len).await {
        Ok(()) => {}
        Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(e) => return Err(SessionEnd::network(e)),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > max {
        return Err(SessionEnd::BadPeer("a frame over the limit"));
    }
    Ok(Some(len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_bytes_go_little_by_little() {
        let ms = Duration::from_millis;
        let begin = Instant::now();
        let start = begin + ms(20);
        let gone = |after| due(100_000, &(start..start + ms(100)), begin + ms(after));
        assert_eq!(gone(0), 0);
        assert_eq!(gone(20), 3_000);
        assert_eq!(gone(67), 50_000);
        assert_eq!(gone(117), 100_000);
        assert_eq!(gone(5_000), 100_000);
        assert_eq!(due(usize::MAX, &(begin..begin), begin), usize::MAX);
        assert_eq!(due(0, &(start..start), begin), 0);
    }
}
