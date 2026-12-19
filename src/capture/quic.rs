use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use ring::{aead, hkdf};
use std::collections::BTreeMap;

const SALT_V1: [u8; 20] = [
    0x38, 0x76, 0x2c, 0xf7, 0xf5, 0x59, 0x34, 0xb3, 0x4d, 0x17, 0x9a, 0xe6, 0xa4, 0xc8, 0x0c, 0xad, 0xcc, 0xbb, 0x7f, 0x0a,
];
const SALT_V2: [u8; 20] = [
    0x0d, 0xed, 0xe3, 0xde, 0xf7, 0x00, 0xa6, 0xdb, 0x81, 0x93, 0x81, 0xbe, 0x6e, 0x26, 0x9d, 0xcb, 0xf9, 0xbd, 0x2e, 0xd9,
];

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, label: &str, len: usize) -> Option<Vec<u8>> {
    let full = format!("tls13 {label}");
    let mut info = Vec::with_capacity(full.len() + 4);
    info.extend_from_slice(&(len as u16).to_be_bytes());
    info.push(full.len() as u8);
    info.extend_from_slice(full.as_bytes());
    info.push(0);
    let parts = [info.as_slice()];
    let mut out = vec![0u8; len];
    prk.expand(&parts, Len(len)).ok()?.fill(&mut out).ok()?;
    Some(out)
}

fn varint(data: &[u8], at: &mut usize) -> Option<u64> {
    let first = *data.get(*at)?;
    let len = 1usize << (first >> 6);
    let bytes = data.get(*at..*at + len)?;
    let mut value = (first & 0x3f) as u64;
    for b in &bytes[1..] {
        value = (value << 8) | *b as u64;
    }
    *at += len;
    Some(value)
}

pub struct Initial {
    pub destination: Vec<u8>,
    pub crypto: Vec<(u64, Vec<u8>)>,
}

pub fn open_initial(datagram: &[u8]) -> Option<Initial> {
    let first = *datagram.first()?;
    if first & 0xc0 != 0xc0 {
        return None;
    }
    let version = u32::from_be_bytes(datagram.get(1..5)?.try_into().ok()?);
    let (salt, initial_type, prefix) = match version {
        1 => (&SALT_V1, 0, "quic"),
        0x6b33_43cf => (&SALT_V2, 1, "quicv2"),
        _ => return None,
    };
    if (first >> 4) & 0x03 != initial_type {
        return None;
    }
    let mut at = 5;
    let dcid_len = *datagram.get(at)? as usize;
    at += 1;
    let dcid = datagram.get(at..at + dcid_len)?.to_vec();
    at += dcid_len;
    let scid_len = *datagram.get(at)? as usize;
    at += 1 + scid_len;
    let token = varint(datagram, &mut at)? as usize;
    at = at.checked_add(token)?;
    let length = varint(datagram, &mut at)? as usize;
    let payload = datagram.get(at..at.checked_add(length)?)?;

    let secret = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&dcid);
    let client = hkdf::Prk::new_less_safe(hkdf::HKDF_SHA256, &expand(&secret, "client in", 32)?);
    let key = expand(&client, &format!("{prefix} key"), 16)?;
    let iv = expand(&client, &format!("{prefix} iv"), 12)?;
    let hp = expand(&client, &format!("{prefix} hp"), 16)?;

    let sample = payload.get(4..20)?;
    let mut mask = GenericArray::clone_from_slice(sample);
    aes::Aes128::new(GenericArray::from_slice(&hp)).encrypt_block(&mut mask);
    let unmasked = first ^ (mask[0] & 0x0f);
    let pn_len = (unmasked & 0x03) as usize + 1;
    let mut header = datagram[..at + pn_len].to_vec();
    header[0] = unmasked;
    let mut number = 0u64;
    for i in 0..pn_len {
        header[at + i] ^= mask[1 + i];
        number = (number << 8) | header[at + i] as u64;
    }
    let mut nonce: [u8; 12] = iv.try_into().ok()?;
    for (i, b) in number.to_be_bytes().iter().enumerate() {
        nonce[4 + i] ^= b;
    }
    let mut body = payload.get(pn_len..)?.to_vec();
    let opening = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &key).ok()?);
    let plain = opening
        .open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(&header), &mut body)
        .ok()?;
    Some(Initial { destination: dcid, crypto: crypto_frames(plain) })
}

fn crypto_frames(plain: &[u8]) -> Vec<(u64, Vec<u8>)> {
    let mut out = vec![];
    let mut at = 0;
    while at < plain.len() {
        let kind = plain[at];
        at += 1;
        match kind {
            0x00 | 0x01 => {}
            0x06 => {
                let Some(offset) = varint(plain, &mut at) else { return out };
                let Some(len) = varint(plain, &mut at) else { return out };
                let Some(data) = plain.get(at..at + len as usize) else { return out };
                out.push((offset, data.to_vec()));
                at += len as usize;
            }
            _ => return out,
        }
    }
    out
}

#[derive(Default)]
pub struct Stream {
    parts: BTreeMap<u64, Vec<u8>>,
}

impl Stream {
    pub fn add(&mut self, parts: Vec<(u64, Vec<u8>)>) {
        for (offset, data) in parts {
            if offset < 65536 {
                self.parts.insert(offset, data);
            }
        }
    }

    pub fn contiguous(&self) -> Vec<u8> {
        let mut out: Vec<u8> = vec![];
        for (offset, data) in &self.parts {
            let offset = *offset as usize;
            if offset > out.len() {
                break;
            }
            let skip = out.len() - offset;
            if skip < data.len() {
                out.extend_from_slice(&data[skip..]);
            }
        }
        out
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn seal_initial(dcid: &[u8], number: u32, frames: &[u8]) -> Vec<u8> {
        let secret = hkdf::Salt::new(hkdf::HKDF_SHA256, &SALT_V1).extract(dcid);
        let client = hkdf::Prk::new_less_safe(hkdf::HKDF_SHA256, &expand(&secret, "client in", 32).unwrap());
        let key = expand(&client, "quic key", 16).unwrap();
        let iv = expand(&client, "quic iv", 12).unwrap();
        let hp = expand(&client, "quic hp", 16).unwrap();
        let mut body = frames.to_vec();
        body.resize(body.len().max(1162), 0);
        let mut header = vec![0xc3, 0, 0, 0, 1, dcid.len() as u8];
        header.extend_from_slice(dcid);
        header.extend_from_slice(&[0, 0]);
        let length = (body.len() + 16 + 4) as u16;
        header.extend_from_slice(&(length | 0x4000).to_be_bytes());
        let at = header.len();
        header.extend_from_slice(&number.to_be_bytes());
        let mut nonce: [u8; 12] = iv.try_into().unwrap();
        for (i, b) in (number as u64).to_be_bytes().iter().enumerate() {
            nonce[4 + i] ^= b;
        }
        let sealing = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &key).unwrap());
        sealing
            .seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(&header), &mut body)
            .unwrap();
        let mut mask = GenericArray::clone_from_slice(&body[..16]);
        aes::Aes128::new(GenericArray::from_slice(&hp)).encrypt_block(&mut mask);
        header[0] ^= mask[0] & 0x0f;
        for i in 0..4 {
            header[at + i] ^= mask[1 + i];
        }
        header.extend_from_slice(&body);
        header
    }

    #[test]
    fn derives_the_published_rfc9001_client_keys() {
        let dcid = [0x83, 0x94, 0xc8, 0xf0, 0x3e, 0x51, 0x57, 0x08];
        let secret = hkdf::Salt::new(hkdf::HKDF_SHA256, &SALT_V1).extract(&dcid);
        let client = hkdf::Prk::new_less_safe(hkdf::HKDF_SHA256, &expand(&secret, "client in", 32).unwrap());
        let hex = |v: Vec<u8>| v.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(expand(&client, "quic key", 16).unwrap()), "1f369613dd76d5467730efcbe3b1a22d");
        assert_eq!(hex(expand(&client, "quic iv", 12).unwrap()), "fa044b2f42a3fd3b46fb255c");
        assert_eq!(hex(expand(&client, "quic hp", 16).unwrap()), "9f50449e04a0e810283a1e9933adedd2");
    }

    #[test]
    fn opens_a_sealed_initial_and_joins_out_of_order_frames() {
        let mut frames = vec![0x06, 0x05, 0x05];
        frames.extend_from_slice(b"world");
        frames.extend_from_slice(&[0x01, 0x06, 0x00, 0x05]);
        frames.extend_from_slice(b"hello");
        let packet = seal_initial(&[1, 2, 3, 4, 5, 6, 7, 8], 2, &frames);
        let initial = open_initial(&packet).unwrap();
        assert_eq!(initial.destination, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let mut stream = Stream::default();
        stream.add(initial.crypto);
        assert_eq!(stream.contiguous(), b"helloworld");
    }

    #[test]
    fn rejects_tampered_packets() {
        let mut packet = seal_initial(&[1, 2, 3, 4], 2, &[0x01]);
        let last = packet.len() - 1;
        packet[last] ^= 1;
        assert!(open_initial(&packet).is_none());
        assert!(open_initial(&[]).is_none());
        assert!(open_initial(&[0xc0; 8]).is_none());
    }
}
