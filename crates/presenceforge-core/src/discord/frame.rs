//! Framing del IPC de Discord.
//!
//! Cada mensaje es una cabecera de 8 bytes (`opcode: u32` y `len: u32`, ambos *little
//! endian*) seguida de `len` bytes de JSON UTF-8 (`docs/RESEARCH.md` §2).
//!
//! - [`encode`] produce **un único buffer** por frame: escribir cabecera y cuerpo por
//!   separado puede romper el pipe.
//! - [`FrameDecoder`] es incremental: admite frames partidos en varias lecturas y varios
//!   frames pegados en una sola, y valida la cabecera **antes** de esperar el cuerpo, así
//!   que una cabecera corrupta nunca provoca reservas de memoria enormes.

use thiserror::Error;

/// Tamaño de la cabecera de un frame.
pub const HEADER_LEN: usize = 8;

/// Tamaño máximo de un frame completo, cabecera incluida (el de `discord-rpc`).
pub const MAX_FRAME_LEN: usize = 64 * 1024;

/// Tamaño máximo del cuerpo JSON de un frame.
pub const MAX_PAYLOAD_LEN: usize = MAX_FRAME_LEN - HEADER_LEN;

/// Tipo de frame. Los valores desconocidos se rechazan (nunca se transmutan).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Opcode {
    /// Apertura de sesión: `{"v":1,"client_id":"…"}`.
    Handshake,
    /// Mensaje RPC (comandos, respuestas y eventos).
    Frame,
    /// Cierre con `{code, message}`; lo puede enviar cualquiera de los dos extremos.
    Close,
    /// Latido de Discord; se responde con [`Opcode::Pong`] y el mismo cuerpo.
    Ping,
    /// Respuesta a un [`Opcode::Ping`].
    Pong,
}

impl Opcode {
    /// Valor numérico en la cabecera.
    pub const fn code(self) -> u32 {
        match self {
            Self::Handshake => 0,
            Self::Frame => 1,
            Self::Close => 2,
            Self::Ping => 3,
            Self::Pong => 4,
        }
    }
}

impl TryFrom<u32> for Opcode {
    type Error = FrameError;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Handshake),
            1 => Ok(Self::Frame),
            2 => Ok(Self::Close),
            3 => Ok(Self::Ping),
            4 => Ok(Self::Pong),
            other => Err(FrameError::UnknownOpcode(other)),
        }
    }
}

/// Un frame completo ya separado del flujo de bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Tipo de frame.
    pub opcode: Opcode,
    /// Cuerpo (JSON en UTF-8; se interpreta en [`super::protocol`]).
    pub payload: Vec<u8>,
}

/// Errores de framing. Tras un error de cabecera el flujo queda desincronizado: la
/// conexión debe cerrarse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum FrameError {
    /// La cabecera trae un opcode que no existe en el protocolo.
    #[error("opcode desconocido: {0}")]
    UnknownOpcode(u32),
    /// El cuerpo declarado (o el que se intenta enviar) supera el máximo.
    #[error("frame de {len} bytes: el máximo es {max}")]
    TooLarge {
        /// Tamaño del cuerpo declarado o enviado.
        len: usize,
        /// Máximo admitido ([`MAX_PAYLOAD_LEN`]).
        max: usize,
    },
    /// El otro extremo cerró la conexión a mitad de un frame.
    #[error("conexión cerrada a mitad de un frame ({buffered} bytes sin completar)")]
    Truncated {
        /// Bytes recibidos que no llegaron a formar un frame.
        buffered: usize,
    },
}

/// Serializa un frame en un único buffer (cabecera + cuerpo).
pub fn encode(opcode: Opcode, payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    let too_large = FrameError::TooLarge {
        len: payload.len(),
        max: MAX_PAYLOAD_LEN,
    };
    if payload.len() > MAX_PAYLOAD_LEN {
        return Err(too_large);
    }
    let len = u32::try_from(payload.len()).map_err(|_| too_large)?;
    let mut buf = Vec::with_capacity(HEADER_LEN + payload.len());
    buf.extend_from_slice(&opcode.code().to_le_bytes());
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(payload);
    Ok(buf)
}

/// Decodificador incremental de frames.
///
/// Se le pasan los bytes tal como llegan ([`FrameDecoder::push`]) y se extraen los frames
/// completos con [`FrameDecoder::next_frame`]. No hace E/S, así que su uso dentro de un
/// `select!` es seguro ante cancelaciones: el estado parcial vive aquí, no en un futuro.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    /// Crea un decodificador vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// Añade bytes recibidos.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Bytes recibidos que aún no forman un frame completo.
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// Extrae el siguiente frame completo, si lo hay.
    ///
    /// La cabecera se valida en cuanto llega: un opcode desconocido o un tamaño excesivo
    /// fallan sin esperar al cuerpo.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        let (Some(raw_opcode), Some(raw_len)) =
            (read_u32_le(&self.buf, 0), read_u32_le(&self.buf, 4))
        else {
            return Ok(None);
        };
        let opcode = Opcode::try_from(raw_opcode)?;
        let len = usize::try_from(raw_len).unwrap_or(usize::MAX);
        if len > MAX_PAYLOAD_LEN {
            return Err(FrameError::TooLarge {
                len,
                max: MAX_PAYLOAD_LEN,
            });
        }
        let total = HEADER_LEN + len;
        let Some(payload) = self.buf.get(HEADER_LEN..total) else {
            return Ok(None);
        };
        let frame = Frame {
            opcode,
            payload: payload.to_vec(),
        };
        self.buf.drain(..total);
        Ok(Some(frame))
    }

    /// Comprueba que no quedan restos al cerrarse la conexión.
    pub fn finish(&self) -> Result<(), FrameError> {
        if self.buf.is_empty() {
            Ok(())
        } else {
            Err(FrameError::Truncated {
                buffered: self.buf.len(),
            })
        }
    }
}

fn read_u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const ALL: [Opcode; 5] = [
        Opcode::Handshake,
        Opcode::Frame,
        Opcode::Close,
        Opcode::Ping,
        Opcode::Pong,
    ];

    fn header(opcode: u32, len: u32) -> Vec<u8> {
        let mut h = opcode.to_le_bytes().to_vec();
        h.extend_from_slice(&len.to_le_bytes());
        h
    }

    #[test]
    fn opcodes_roundtrip_and_unknown_is_rejected() {
        for op in ALL {
            assert_eq!(Opcode::try_from(op.code()), Ok(op));
        }
        assert_eq!(Opcode::try_from(5), Err(FrameError::UnknownOpcode(5)));
        assert_eq!(
            Opcode::try_from(u32::MAX),
            Err(FrameError::UnknownOpcode(u32::MAX))
        );
    }

    #[test]
    fn encode_writes_little_endian_header_and_body_in_one_buffer() {
        let buf = encode(Opcode::Frame, br#"{"a":1}"#).unwrap();
        assert_eq!(&buf[..8], &[1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(&buf[8..], br#"{"a":1}"#);
    }

    #[test]
    fn handshake_length_is_computed_not_hardcoded() {
        // La documentación de Discord etiqueta mal este ejemplo (45 en vez de 40).
        let body = br#"{"v":1,"client_id":"1234567890123456789"}"#;
        let buf = encode(Opcode::Handshake, body).unwrap();
        assert_eq!(read_u32_le(&buf, 4), Some(41));
        assert_eq!(buf.len(), HEADER_LEN + 41);
    }

    #[test]
    fn encode_rejects_oversized_payload_and_accepts_the_maximum() {
        let max = vec![b'x'; MAX_PAYLOAD_LEN];
        assert_eq!(encode(Opcode::Frame, &max).unwrap().len(), MAX_FRAME_LEN);
        let over = vec![b'x'; MAX_PAYLOAD_LEN + 1];
        assert_eq!(
            encode(Opcode::Frame, &over),
            Err(FrameError::TooLarge {
                len: MAX_PAYLOAD_LEN + 1,
                max: MAX_PAYLOAD_LEN
            })
        );
    }

    #[test]
    fn decoder_waits_for_complete_header_and_body() {
        let mut d = FrameDecoder::new();
        let buf = encode(Opcode::Ping, b"hola").unwrap();
        for byte in &buf[..buf.len() - 1] {
            d.push(std::slice::from_ref(byte));
            assert_eq!(d.next_frame(), Ok(None));
        }
        d.push(&buf[buf.len() - 1..]);
        assert_eq!(
            d.next_frame(),
            Ok(Some(Frame {
                opcode: Opcode::Ping,
                payload: b"hola".to_vec()
            }))
        );
        assert_eq!(d.buffered(), 0);
        assert_eq!(d.finish(), Ok(()));
    }

    #[test]
    fn decoder_splits_several_frames_received_together() {
        let mut stream = encode(Opcode::Frame, b"uno").unwrap();
        stream.extend(encode(Opcode::Close, b"").unwrap());
        stream.extend(encode(Opcode::Pong, b"tres").unwrap());
        let mut d = FrameDecoder::new();
        d.push(&stream);
        let ops: Vec<_> = std::iter::from_fn(|| d.next_frame().unwrap())
            .map(|f| (f.opcode, f.payload))
            .collect();
        assert_eq!(
            ops,
            vec![
                (Opcode::Frame, b"uno".to_vec()),
                (Opcode::Close, Vec::new()),
                (Opcode::Pong, b"tres".to_vec()),
            ]
        );
    }

    #[test]
    fn oversized_header_fails_before_the_body_arrives() {
        let mut d = FrameDecoder::new();
        d.push(&header(1, u32::MAX));
        assert_eq!(
            d.next_frame(),
            Err(FrameError::TooLarge {
                len: u32::MAX as usize,
                max: MAX_PAYLOAD_LEN
            })
        );
        let mut d = FrameDecoder::new();
        d.push(&header(1, u32::try_from(MAX_PAYLOAD_LEN + 1).unwrap()));
        assert!(matches!(d.next_frame(), Err(FrameError::TooLarge { .. })));
    }

    #[test]
    fn garbage_header_is_an_unknown_opcode() {
        let mut d = FrameDecoder::new();
        d.push(b"GET / HTTP/1.1\r\n");
        assert!(matches!(d.next_frame(), Err(FrameError::UnknownOpcode(_))));
    }

    #[test]
    fn disconnect_mid_frame_is_reported_as_truncated() {
        let mut d = FrameDecoder::new();
        let buf = encode(Opcode::Frame, b"incompleto").unwrap();
        d.push(&buf[..11]);
        assert_eq!(d.next_frame(), Ok(None));
        assert_eq!(d.finish(), Err(FrameError::Truncated { buffered: 11 }));
    }

    fn opcode_strategy() -> impl Strategy<Value = Opcode> {
        prop::sample::select(ALL.to_vec())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        /// Cualquier secuencia de frames, troceada en cualquier sitio, se decodifica igual.
        #[test]
        fn roundtrip_with_arbitrary_chunking(
            frames in prop::collection::vec(
                (opcode_strategy(), prop::collection::vec(any::<u8>(), 0..300)),
                1..6,
            ),
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..12),
        ) {
            let mut stream = Vec::new();
            for (op, payload) in &frames {
                stream.extend(encode(*op, payload).unwrap());
            }
            let mut points: Vec<usize> = cuts.iter().map(|i| i.index(stream.len() + 1)).collect();
            points.push(0);
            points.push(stream.len());
            points.sort_unstable();
            points.dedup();

            let mut d = FrameDecoder::new();
            let mut decoded = Vec::new();
            for pair in points.windows(2) {
                d.push(&stream[pair[0]..pair[1]]);
                while let Some(f) = d.next_frame().unwrap() {
                    decoded.push((f.opcode, f.payload));
                }
            }
            prop_assert_eq!(decoded, frames);
            prop_assert_eq!(d.finish(), Ok(()));
        }

        /// Bytes arbitrarios nunca provocan un pánico: o salen frames, o un error tipado,
        /// o el decodificador espera más datos.
        #[test]
        fn arbitrary_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
            let mut d = FrameDecoder::new();
            d.push(&bytes);
            for _ in 0..=bytes.len() {
                match d.next_frame() {
                    Ok(Some(f)) => prop_assert!(f.payload.len() <= MAX_PAYLOAD_LEN),
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }
}
