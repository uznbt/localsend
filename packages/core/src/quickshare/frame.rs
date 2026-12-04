//! Length-prefixed framing of the Quick Share LAN transport.
//!
//! Every message on the wire is a 4-byte big-endian length followed by that
//! many bytes of protobuf. The length limit matches the one NearDrop and the
//! Android implementation apply, so a corrupted length cannot make us
//! allocate without bound.

use crate::quickshare::error::{QuickShareError, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The largest frame either side accepts.
pub const MAX_FRAME_LENGTH: usize = 5 * 1024 * 1024;

pub async fn write_frame<W>(writer: &mut W, frame: &[u8]) -> Result<()>
where
    W: AsyncWrite + Unpin,
{
    if frame.len() > MAX_FRAME_LENGTH {
        return Err(QuickShareError::Protocol(format!(
            "frame of {} bytes exceeds the {} byte limit",
            frame.len(),
            MAX_FRAME_LENGTH
        )));
    }
    writer
        .write_all(&(frame.len() as u32).to_be_bytes())
        .await?;
    writer.write_all(frame).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_frame<R>(reader: &mut R) -> Result<Vec<u8>>
where
    R: AsyncRead + Unpin,
{
    let mut length = [0u8; 4];
    reader.read_exact(&mut length).await?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_FRAME_LENGTH {
        return Err(QuickShareError::Protocol(format!(
            "frame of {length} bytes exceeds the {MAX_FRAME_LENGTH} byte limit"
        )));
    }
    let mut frame = vec![0u8; length];
    reader.read_exact(&mut frame).await?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut client, mut server) = tokio::io::duplex(64);

        let writer = tokio::spawn(async move {
            write_frame(&mut client, b"hello").await.unwrap();
            write_frame(&mut client, b"").await.unwrap();
        });

        assert_eq!(read_frame(&mut server).await.unwrap(), b"hello");
        assert_eq!(read_frame(&mut server).await.unwrap(), b"");
        writer.await.unwrap();
    }

    #[tokio::test]
    async fn oversized_frames_are_rejected() {
        let (mut client, mut server) = tokio::io::duplex(64);
        client
            .write_all(&((MAX_FRAME_LENGTH as u32 + 1).to_be_bytes()))
            .await
            .unwrap();

        let error = read_frame(&mut server).await.unwrap_err();
        assert!(matches!(error, QuickShareError::Protocol(_)));
    }
}
