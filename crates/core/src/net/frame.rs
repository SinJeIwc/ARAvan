//! Messages on a stream: the length as `u32`, little-endian, then the bytes.

use iroh::endpoint::{ReadExactError, RecvStream, SendStream};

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
    let mut bytes = vec![0; len];
    recv.read_exact(&mut bytes)
        .await
        .map_err(SessionEnd::network)?;
    Ok(Some(bytes))
}
