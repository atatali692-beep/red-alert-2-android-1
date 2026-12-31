/// Clean-room LZO1X-1 decompressor (Westwood Format5 used by RA2 IsoMapPack5).
pub fn lzo1x_decompress(src: &[u8]) -> Result<Vec<u8>, String> {
    if src.is_empty() {
        return Ok(Vec::new());
    }

    let mut out: Vec<u8> = Vec::with_capacity(src.len().saturating_mul(2));
    let mut ip: usize = 0;

    let read_u8 = |ip: &mut usize| -> Result<u8, String> {
        let b = *src
            .get(*ip)
            .ok_or_else(|| format!("LZO1X unexpected EOF at offset {}", *ip))?;
        *ip += 1;
        Ok(b)
    };

    let copy_literals = |ip: &mut usize, out: &mut Vec<u8>, count: usize| -> Result<(), String> {
        let end = ip
            .checked_add(count)
            .ok_or_else(|| "LZO1X literal length overflow".to_string())?;
        let slice = src
            .get(*ip..end)
            .ok_or_else(|| format!("LZO1X literal overrun at offset {}", *ip))?;
        out.extend_from_slice(slice);
        *ip = end;
        Ok(())
    };

    let copy_match = |out: &mut Vec<u8>, dist: usize, m_len: usize| -> Result<(), String> {
        if dist == 0 || dist > out.len() {
            return Err(format!(
                "LZO1X invalid back-reference dist={} out_len={}",
                dist,
                out.len()
            ));
        }
        let start = out.len() - dist;
        for i in 0..m_len {
            let b = out[start + i];
            out.push(b);
        }
        Ok(())
    };

    enum State {
        Main,
        FirstLiteralRun,
        Match,
    }

    let mut t: usize = read_u8(&mut ip)? as usize;
    let mut state = if t > 17 {
        copy_literals(&mut ip, &mut out, t - 17)?;
        t = read_u8(&mut ip)? as usize;
        State::FirstLiteralRun
    } else {
        State::Main
    };

    loop {
        match state {
            State::Main => {
                if t < 16 {
                    if t == 0 {
                        while src.get(ip) == Some(&0) {
                            t += 255;
                            ip += 1;
                        }
                        t += 15 + read_u8(&mut ip)? as usize;
                    }
                    copy_literals(&mut ip, &mut out, t + 3)?;
                    t = read_u8(&mut ip)? as usize;
                    state = State::FirstLiteralRun;
                    continue;
                }
                state = State::Match;
            }
            State::FirstLiteralRun => {
                if t < 16 {
                    let b = read_u8(&mut ip)? as usize;
                    let dist = 1 + 0x0800 + (t >> 2) + (b << 2);
                    copy_match(&mut out, dist, 3)?;

                    let trailing = (src[ip - 2] & 3) as usize;
                    if trailing == 0 {
                        if ip >= src.len() {
                            return Ok(out);
                        }
                        t = read_u8(&mut ip)? as usize;
                        state = State::Main;
                    } else {
                        copy_literals(&mut ip, &mut out, trailing)?;
                        t = read_u8(&mut ip)? as usize;
                        state = State::Match;
                    }
                } else {
                    state = State::Match;
                }
            }
            State::Match => {
                if t >= 64 {
                    let b = read_u8(&mut ip)? as usize;
                    let dist = 1 + ((t >> 2) & 7) + (b << 3);
                    let m_len = (t >> 5) + 1;
                    copy_match(&mut out, dist, m_len)?;
                } else if t >= 32 {
                    let mut len = t & 31;
                    if len == 0 {
                        while src.get(ip) == Some(&0) {
                            len += 255;
                            ip += 1;
                        }
                        len += 31 + read_u8(&mut ip)? as usize;
                    }
                    let m_len = len + 2;
                    let lo = read_u8(&mut ip)? as usize;
                    let hi = read_u8(&mut ip)? as usize;
                    let dist = 1 + (lo >> 2) + (hi << 6);
                    copy_match(&mut out, dist, m_len)?;
                } else if t >= 16 {
                    let mut m_pos = (t & 8) << 11;
                    let mut len = t & 7;
                    if len == 0 {
                        while src.get(ip) == Some(&0) {
                            len += 255;
                            ip += 1;
                        }
                        len += 7 + read_u8(&mut ip)? as usize;
                    }
                    let m_len = len + 2;
                    let lo = read_u8(&mut ip)? as usize;
                    let hi = read_u8(&mut ip)? as usize;
                    m_pos += (lo >> 2) + (hi << 6);
                    if m_pos == 0 {
                        return Ok(out);
                    }
                    copy_match(&mut out, m_pos + 0x4000, m_len)?;
                } else {
                    let b = read_u8(&mut ip)? as usize;
                    let dist = 1 + (t >> 2) + (b << 2);
                    copy_match(&mut out, dist, 2)?;
                }

                let trailing = (src[ip - 2] & 3) as usize;
                if trailing == 0 {
                    if ip >= src.len() {
                        return Ok(out);
                    }
                    t = read_u8(&mut ip)? as usize;
                    state = State::Main;
                } else {
                    copy_literals(&mut ip, &mut out, trailing)?;
                    t = read_u8(&mut ip)? as usize;
                    state = State::Match;
                }
            }
        }
    }
}

/// Decompresses a chunked RA2 Format5 payload ([u16 comp_len, u16 uncomp_len, lzo_bytes]...).
pub fn decompress_format5_chunks(packed: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= packed.len() {
        let comp_len = u16::from_le_bytes([packed[pos], packed[pos + 1]]) as usize;
        let uncomp_len = u16::from_le_bytes([packed[pos + 2], packed[pos + 3]]) as usize;
        pos += 4;
        if pos + comp_len > packed.len() {
            return Err(format!(
                "Truncated Format5 chunk at offset {pos}: need {comp_len}, have {}",
                packed.len() - pos
            ));
        }
        let chunk = lzo1x_decompress(&packed[pos..pos + comp_len])?;
        if chunk.len() != uncomp_len {
            return Err(format!(
                "Format5 chunk size mismatch: got {}, expected {}",
                chunk.len(),
                uncomp_len
            ));
        }
        out.extend_from_slice(&chunk);
        pos += comp_len;
    }
    Ok(out)
}
