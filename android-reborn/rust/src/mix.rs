use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use blowfish::Blowfish;
use cipher::generic_array::GenericArray;
use cipher::{BlockDecrypt, KeyInit};
use num_bigint::BigUint;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Public modulus (320-bit DER INTEGER) used by Westwood Studios MIX archives.
const WESTWOOD_PUBKEY_B64: &str = "AihRvNoIbTn85FZRYNZRcT+i6KpU+maCsEqr3Q5q+LDB5tH7Tz2qQ38V";
const WESTWOOD_EXPONENT: u32 = 65537;

pub const FLAG_CHECKSUM: u32 = 0x0001_0000;
pub const FLAG_ENCRYPTED: u32 = 0x0002_0000;

#[derive(Debug, Clone)]
pub struct MixEntry {
    pub id: u32,
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct MixArchive {
    pub encrypted: bool,
    pub has_checksum: bool,
    pub file_count: usize,
    pub body_offset: u64,
    pub body_size: u64,
    pub entries: Vec<MixEntry>,
    pub by_id: HashMap<u32, MixEntry>,
}

/// Computes the exact Westwood RA2/TS MIX filename hash (length-padded uppercase CRC32).
pub fn westwood_id(name: &str) -> u32 {
    let mut bytes: Vec<u8> = name.to_ascii_uppercase().into_bytes();
    let len = bytes.len();
    let blocks = len >> 2;
    let rem = len & 3;
    if rem != 0 {
        let base = blocks << 2;
        bytes.push(rem as u8);
        let pad_byte = bytes[base];
        for _ in 0..(3 - rem) {
            bytes.push(pad_byte);
        }
    }
    crc32fast::hash(&bytes)
}

/// Decrypts the 80-byte Westwood key_source into a 56-byte (448-bit) Blowfish key.
pub fn derive_blowfish_key(key_source: &[u8]) -> Result<[u8; 56], String> {
    if key_source.len() < 80 {
        return Err(format!(
            "Invalid key source length: expected 80, got {}",
            key_source.len()
        ));
    }

    let raw_pub = BASE64
        .decode(WESTWOOD_PUBKEY_B64)
        .map_err(|e| format!("Failed to decode Westwood public key: {e}"))?;
    if raw_pub.len() != 42 || raw_pub[0] != 0x02 || raw_pub[1] != 0x28 {
        return Err("Unexpected Westwood DER public key layout".to_string());
    }

    let modulus = BigUint::from_bytes_be(&raw_pub[2..42]);
    let exponent = BigUint::from(WESTWOOD_EXPONENT);

    let mut plain = Vec::with_capacity(78);
    for chunk in key_source[..80].chunks_exact(40) {
        let c = BigUint::from_bytes_le(chunk);
        let m = c.modpow(&exponent, &modulus);
        let m_bytes = m.to_bytes_le();
        let mut out_block = [0u8; 39];
        let copy_len = m_bytes.len().min(39);
        out_block[..copy_len].copy_from_slice(&m_bytes[..copy_len]);
        plain.extend_from_slice(&out_block);
    }

    let mut key = [0u8; 56];
    key.copy_from_slice(&plain[..56]);
    Ok(key)
}

fn decrypt_blowfish_ecb(key: &[u8; 56], data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() % 8 != 0 {
        return Err(format!(
            "Blowfish ECB input must be a multiple of 8 bytes, got {}",
            data.len()
        ));
    }
    let cipher = <Blowfish as KeyInit>::new_from_slice(key)
        .map_err(|e| format!("Blowfish key init failed: {e}"))?;
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(8) {
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
    }
    Ok(out)
}

fn read_u16_le(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

impl MixArchive {
    /// Parses a MIX header/index from any Read+Seek source without modifying it.
    pub fn parse_from_reader<R: Read + Seek>(reader: &mut R, base_offset: u64, total_size: u64) -> Result<Self, String> {
        if total_size < 6 {
            return Err("MIX archive is empty or smaller than 6 bytes".to_string());
        }

        reader
            .seek(SeekFrom::Start(base_offset))
            .map_err(|e| format!("Seek failed: {e}"))?;
        let mut head = [0u8; 6];
        reader
            .read_exact(&mut head)
            .map_err(|e| format!("Read MIX header failed: {e}"))?;

        let first_u16 = read_u16_le(&head, 0);
        if first_u16 != 0 {
            let count = first_u16 as usize;
            let body_size = read_u32_le(&head, 2) as u64;
            let index_len = count
                .checked_mul(12)
                .ok_or_else(|| "MIX index overflow".to_string())?;
            let body_offset = 6 + index_len as u64;
            if body_offset > total_size {
                return Err("MIX index exceeds file size".to_string());
            }

            let mut index_bytes = vec![0u8; index_len];
            reader
                .read_exact(&mut index_bytes)
                .map_err(|e| format!("Read MIX index failed: {e}"))?;

            return Self::build_archive(false, false, count, body_offset, body_size, &index_bytes, total_size);
        }

        let flags = read_u32_le(&head, 0);
        let has_checksum = (flags & FLAG_CHECKSUM) != 0;
        let encrypted = (flags & FLAG_ENCRYPTED) != 0;
        let checksum_len = if has_checksum { 20u64 } else { 0u64 };

        if !encrypted {
            if total_size < 10 {
                return Err("Extended unencrypted MIX header truncated".to_string());
            }
            let mut ext = [0u8; 6];
            ext[..2].copy_from_slice(&head[4..6]);
            reader
                .read_exact(&mut ext[2..6])
                .map_err(|e| format!("Read extended MIX header failed: {e}"))?;
            let count = read_u16_le(&ext, 0) as usize;
            let body_size = read_u32_le(&ext, 2) as u64;
            let index_len = count
                .checked_mul(12)
                .ok_or_else(|| "MIX index overflow".to_string())?;
            let body_offset = 10 + index_len as u64;
            if body_offset + checksum_len > total_size {
                return Err("Extended MIX index exceeds file size".to_string());
            }

            let mut index_bytes = vec![0u8; index_len];
            reader
                .read_exact(&mut index_bytes)
                .map_err(|e| format!("Read extended MIX index failed: {e}"))?;

            return Self::build_archive(false, has_checksum, count, body_offset, body_size, &index_bytes, total_size);
        }

        if total_size < 92 {
            return Err("Encrypted MIX header truncated".to_string());
        }

        let mut key_source = [0u8; 80];
        key_source[..2].copy_from_slice(&head[4..6]);
        reader
            .read_exact(&mut key_source[2..80])
            .map_err(|e| format!("Read MIX key source failed: {e}"))?;

        let bf_key = derive_blowfish_key(&key_source)?;

        let mut first_enc_block = [0u8; 8];
        reader
            .read_exact(&mut first_enc_block)
            .map_err(|e| format!("Read first encrypted MIX block failed: {e}"))?;
        let first_dec = decrypt_blowfish_ecb(&bf_key, &first_enc_block)?;
        let count = read_u16_le(&first_dec, 0) as usize;
        let body_size = read_u32_le(&first_dec, 2) as u64;

        let raw_header_len = 6usize
            .checked_add(count.checked_mul(12).ok_or_else(|| "MIX index overflow".to_string())?)
            .ok_or_else(|| "MIX header overflow".to_string())?;
        let enc_header_len = ((raw_header_len + 7) / 8) * 8;
        let body_offset = 84 + enc_header_len as u64;

        if body_offset + checksum_len > total_size {
            return Err(format!(
                "Decrypted MIX header invalid (count={count}, body_offset={body_offset}, size={total_size})"
            ));
        }

        let remaining_enc = enc_header_len - 8;
        let mut full_enc = Vec::with_capacity(enc_header_len);
        full_enc.extend_from_slice(&first_enc_block);
        if remaining_enc > 0 {
            let mut rest = vec![0u8; remaining_enc];
            reader
                .read_exact(&mut rest)
                .map_err(|e| format!("Read encrypted MIX index failed: {e}"))?;
            full_enc.extend_from_slice(&rest);
        }

        let full_dec = decrypt_blowfish_ecb(&bf_key, &full_enc)?;
        let index_bytes = &full_dec[6..raw_header_len];

        Self::build_archive(true, has_checksum, count, body_offset, body_size, index_bytes, total_size)
    }

    pub fn open_file(path: &Path) -> Result<(File, Self), String> {
        let mut file = File::open(path)
            .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let total_size = file
            .metadata()
            .map_err(|e| format!("Cannot stat {}: {e}", path.display()))?
            .len();
        let archive = Self::parse_from_reader(&mut file, 0, total_size)?;
        Ok((file, archive))
    }

    fn build_archive(
        encrypted: bool,
        has_checksum: bool,
        count: usize,
        body_offset: u64,
        body_size: u64,
        index_bytes: &[u8],
        total_size: u64,
    ) -> Result<Self, String> {
        let mut entries = Vec::with_capacity(count);
        let mut by_id = HashMap::with_capacity(count);
        for i in 0..count {
            let off = i * 12;
            let id = read_u32_le(index_bytes, off);
            let rel_offset = read_u32_le(index_bytes, off + 4) as u64;
            let size = read_u32_le(index_bytes, off + 8) as u64;
            let entry = MixEntry {
                id,
                offset: rel_offset,
                size,
            };
            by_id.insert(id, entry.clone());
            entries.push(entry);
        }

        let checksum_len = if has_checksum { 20u64 } else { 0u64 };
        if body_offset.saturating_add(body_size).saturating_add(checksum_len) != total_size {
            return Err(format!(
                "MIX size mismatch: calc={} != actual={}",
                body_offset.saturating_add(body_size).saturating_add(checksum_len),
                total_size
            ));
        }

        Ok(Self {
            encrypted,
            has_checksum,
            file_count: count,
            body_offset,
            body_size,
            entries,
            by_id,
        })
    }

    pub fn find_by_name(&self, name: &str) -> Option<&MixEntry> {
        self.by_id.get(&westwood_id(name))
    }

    pub fn read_entry_bytes<R: Read + Seek>(
        &self,
        reader: &mut R,
        parent_base: u64,
        entry: &MixEntry,
    ) -> Result<Vec<u8>, String> {
        let abs_offset = parent_base + self.body_offset + entry.offset;
        reader
            .seek(SeekFrom::Start(abs_offset))
            .map_err(|e| format!("Seek entry failed: {e}"))?;
        let mut buf = vec![0u8; entry.size as usize];
        reader
            .read_exact(&mut buf)
            .map_err(|e| format!("Read entry failed: {e}"))?;
        Ok(buf)
    }
}

/// Parses an XCC Local Mix Database ("local mix database.dat") to recover plaintext filenames.
pub fn parse_lmd(bytes: &[u8]) -> Vec<String> {
    if bytes.len() < 52 || !bytes.starts_with(b"XCC by Olaf van der Spek") {
        return Vec::new();
    }
    bytes[52..]
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_westwood_ids_match_known_ra2_values() {
        assert_eq!(westwood_id("local.mix"), 0xA854_8FD9);
        assert_eq!(westwood_id("conquer.mix"), 0x55DE_03CC);
        assert_eq!(westwood_id("audio.mix"), 0xAD29_ACFA);
        assert_eq!(westwood_id("ra2.csf"), 0x7F6F_BCDF);
        assert_eq!(westwood_id("cameo.mix"), 0x451C_5DF2);
        assert_eq!(westwood_id("local mix database.dat"), 0x366E_051F);
        assert_eq!(westwood_id("grinder.wav"), 0xBD3A_DDDE);
        assert_eq!(westwood_id("hm2.wav"), 0xDFAF_5ECF);
    }
}
