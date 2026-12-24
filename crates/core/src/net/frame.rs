//! Messages on a stream: the length as `u32`, little-endian, then the bytes.

use std::time::Duration;

use iroh::endpoint::{ReadExactError, RecvStream, SendStream};
use tokio::time::timeout;

use super::SessionEnd;

pub(crate) async fn write(send: &mut SendStream, bytes: &[u8]) -> Result<(), SessionEnd> {
    let len = u32::try_from(bytes.len()).map_err(|_| SessionEnd::BadPeer("too large"))?;
    send.write_all(&len.to_le_bytes())
        .await
        .map_err(SessionEnd::network)?;
    send.write_all(bytes).await.map_err(SessionEnd::network)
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
