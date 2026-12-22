//! ช่องทางเข้ารหัสด้วย Noise เหนือ TCP
//!
//! - เชื่อมปกติ: `IK` ฝั่งต่อรู้กุญแจของอีกฝั่งอยู่แล้ว ฝั่งรับตรวจกุญแจกับรายชื่อใน Pod ก่อนตอบ
//! - จับคู่: `IKpsk1` เพิ่มรหัสลับจาก QR ผู้ที่ไม่เห็น QR จึงผ่านข้อความแรกไม่ได้
//!
//! ข้อความแรกของ IK ถูกเล่นซ้ำได้ ฝั่งรับจึงต้องได้รับ `Hello` ก่อนถือว่าเชื่อมสำเร็จ

use serde::{Serialize, de::DeserializeOwned};
use snow::{Builder, HandshakeState, TransportState};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{DeviceId, Error, Identity, Result};

const LINK: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const PAIR: &str = "Noise_IKpsk1_25519_ChaChaPoly_BLAKE2s";
const MAX_FRAME: usize = 65535;
const TAG: usize = 16;
/// ไบต์แรกของแต่ละเฟรมบอกว่ายังมีต่อหรือไม่
const MAX_CHUNK: usize = MAX_FRAME - TAG - 1;
/// เผื่อจากขนาดข้อความสูงสุด 256 KiB สำหรับหัวข้อความ
const MAX_MESSAGE: usize = crate::MAX_TEXT_BYTES + 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Link,
    Pair,
}

impl Mode {
    fn builder(self) -> Result<Builder<'static>> {
        let (pattern, prologue): (_, &[u8]) = match self {
            Mode::Link => (LINK, b"loma/1/link"),
            Mode::Pair => (PAIR, b"loma/1/pair"),
        };
        Ok(Builder::new(pattern.parse()?).prologue(prologue)?)
    }
}

pub(crate) fn generate_keypair() -> Result<snow::Keypair> {
    Ok(Mode::Link.builder()?.generate_keypair()?)
}

pub(crate) async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Vec<u8>> {
    let len = r.read_u16().await? as usize;
    let mut buf = vec![0; len];
    r.read_exact(&mut buf).await?;
    Ok(buf)
}

async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, frame: &[u8]) -> Result<()> {
    let len = u16::try_from(frame.len()).map_err(|_| Error::Malformed)?;
    let mut out = Vec::with_capacity(frame.len() + 2);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(frame);
    Ok(w.write_all(&out).await?)
}

pub(crate) async fn initiate<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    me: &Identity,
    remote: DeviceId,
    secret: Option<&[u8; 32]>,
) -> Result<Channel> {
    let mode = if secret.is_some() { Mode::Pair } else { Mode::Link };
    let mut builder = mode.builder()?.local_private_key(me.private())?.remote_public_key(&remote.0)?;
    if let Some(secret) = secret {
        builder = builder.psk(1, secret)?;
    }
    let mut noise = builder.build_initiator()?;
    stream.write_u8(mode as u8).await?;
    let mut buf = [0; 256];
    let n = noise.write_message(&[], &mut buf)?;
    write_frame(stream, &buf[..n]).await?;
    noise.read_message(&read_frame(stream).await?, &mut buf)?;
    Channel::new(noise)
}

/// `secret` ถูกเรียกเมื่ออีกฝั่งขอจับคู่ `allowed` ถูกเรียกก่อนตอบ เพื่อไม่ตอบเครื่องแปลกหน้าเลย
pub(crate) async fn respond<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    me: &Identity,
    secret: impl FnOnce() -> Option<[u8; 32]>,
    allowed: impl FnOnce(DeviceId) -> bool,
) -> Result<(Channel, DeviceId, Option<[u8; 32]>)> {
    let mode = match stream.read_u8().await? {
        0 => Mode::Link,
        1 => Mode::Pair,
        _ => return Err(Error::Malformed),
    };
    let secret = match mode {
        Mode::Link => None,
        Mode::Pair => Some(secret().ok_or(Error::BadInvite)?),
    };
    let mut builder = mode.builder()?.local_private_key(me.private())?;
    if let Some(secret) = &secret {
        builder = builder.psk(1, secret)?;
    }
    let mut noise = builder.build_responder()?;
    let mut buf = vec![0; MAX_FRAME];
    noise.read_message(&read_frame(stream).await?, &mut buf)?;
    let remote = noise.get_remote_static().and_then(|k| k.try_into().ok()).ok_or(Error::Malformed)?;
    let remote = DeviceId(remote);
    if remote == me.id() || (mode == Mode::Link && !allowed(remote)) {
        return Err(Error::NotPaired);
    }
    let n = noise.write_message(&[], &mut buf)?;
    write_frame(stream, &buf[..n]).await?;
    Ok((Channel::new(noise)?, remote, secret))
}

pub(crate) struct Channel {
    noise: TransportState,
    partial: Vec<u8>,
}

impl Channel {
    fn new(noise: HandshakeState) -> Result<Self> {
        Ok(Self { noise: noise.into_transport_mode()?, partial: Vec::new() })
    }

    pub async fn send<W: AsyncWrite + Unpin, M: Serialize>(&mut self, w: &mut W, msg: &M) -> Result<()> {
        let plain = postcard::to_stdvec(msg).map_err(|_| Error::Malformed)?;
        if plain.len() > MAX_MESSAGE {
            return Err(Error::Malformed);
        }
        let mut chunks = plain.chunks(MAX_CHUNK).peekable();
        let mut buf = vec![0; MAX_FRAME];
        while let Some(chunk) = chunks.next() {
            let mut frame = Vec::with_capacity(chunk.len() + 1);
            frame.push(chunks.peek().is_some() as u8);
            frame.extend_from_slice(chunk);
            let n = self.noise.write_message(&frame, &mut buf)?;
            write_frame(w, &buf[..n]).await?;
        }
        Ok(w.flush().await?)
    }

    /// คืนข้อความเมื่อประกอบครบทุกเฟรมแล้ว
    pub fn receive<M: DeserializeOwned>(&mut self, frame: &[u8]) -> Result<Option<M>> {
        let mut buf = vec![0; frame.len()];
        let n = self.noise.read_message(frame, &mut buf)?;
        let (&more, chunk) = buf[..n].split_first().ok_or(Error::Malformed)?;
        if more > 1 || self.partial.len() + chunk.len() > MAX_MESSAGE {
            return Err(Error::Malformed);
        }
        self.partial.extend_from_slice(chunk);
        if more == 1 {
            return Ok(None);
        }
        let plain = std::mem::take(&mut self.partial);
        postcard::from_bytes(&plain).map(Some).map_err(|_| Error::Malformed)
    }
}
