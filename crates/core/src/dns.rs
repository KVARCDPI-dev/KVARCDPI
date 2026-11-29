//! Wire-формат DNS: разбор запроса и сборка ответа. Без сетевых зависимостей.

#[derive(Debug, Clone)]
pub struct DnsQuestion {
    pub id: u16,
    pub qname: String,
    pub qtype: u16,
    pub qclass: u16,
    /// Полный вопрос (QNAME + QTYPE + QCLASS), чтобы скопировать в ответ.
    pub question: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct DnsAnswer {
    /// Имя записи (может отличаться от вопроса — цепочка CNAME).
    pub name: String,
    pub rtype: u16,
    pub ttl: u32,
    pub data: String,
}

#[inline]
fn u16be(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

/// Разбирает DNS-запрос (только простой QNAME без сжатия, 1 вопрос).
pub fn parse_query(payload: &[u8]) -> Option<DnsQuestion> {
    if payload.len() < 12 {
        return None;
    }
    let flags = u16be(payload, 2)?;
    if flags & 0x8000 != 0 {
        return None; // это уже ответ
    }
    if u16be(payload, 4)? != 1 {
        return None;
    }

    let mut i = 12usize;
    let mut labels: Vec<String> = Vec::new();
    loop {
        let len = *payload.get(i)? as usize;
        if len == 0 {
            i += 1;
            break;
        }
        if len > 63 {
            return None;
        }
        let label = payload.get(i + 1..i + 1 + len)?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        i += 1 + len;
    }
    let qtype = u16be(payload, i)?;
    let qclass = u16be(payload, i + 2)?;
    let end = i + 4;
    if end > payload.len() {
        return None;
    }

    Some(DnsQuestion {
        id: u16be(payload, 0)?,
        qname: labels.join("."),
        qtype,
        qclass,
        question: payload[12..end].to_vec(),
    })
}

/// Собирает DNS-ответ с указанными записями.
pub fn build_response(q: &DnsQuestion, answers: &[DnsAnswer], rcode: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + answers.len() * 40);
    out.extend_from_slice(&q.id.to_be_bytes());
    out.extend_from_slice(&(0x8180u16 | (rcode as u16 & 0x0f)).to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    out.extend_from_slice(&(answers.len() as u16).to_be_bytes()); // ANCOUNT
    out.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    out.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT
    out.extend_from_slice(&q.question);

    for a in answers {
        // Имя записи: если совпадает с вопросом — сжатый указатель,
        // иначе пишем полностью (иначе цепочка CNAME ломается).
        if a.name.eq_ignore_ascii_case(&q.qname) {
            out.extend_from_slice(&0xC00Cu16.to_be_bytes());
        } else {
            let encoded = encode_name(&a.name);
            out.extend_from_slice(&encoded);
        }
        out.extend_from_slice(&a.rtype.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes()); // IN
        out.extend_from_slice(&a.ttl.to_be_bytes());
        let rdata = encode_rdata(a.rtype, &a.data);
        out.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        out.extend_from_slice(&rdata);
    }
    out
}

fn encode_rdata(rtype: u16, data: &str) -> Vec<u8> {
    match rtype {
        1 => data
            .parse::<std::net::Ipv4Addr>()
            .map(|a| a.octets().to_vec())
            .unwrap_or_default(),
        28 => data
            .parse::<std::net::Ipv6Addr>()
            .map(|a| a.octets().to_vec())
            .unwrap_or_default(),
        5 => encode_name(data),
        _ => Vec::new(),
    }
}

pub fn encode_name(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return Vec::new();
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_builds() {
        let mut q = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
        q.extend_from_slice(&[
            7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0,
        ]);
        q.extend_from_slice(&1u16.to_be_bytes());
        q.extend_from_slice(&1u16.to_be_bytes());
        let parsed = parse_query(&q).unwrap();
        assert_eq!(parsed.qname, "example.com");
        assert_eq!(parsed.qtype, 1);

        let ans = DnsAnswer {
            name: "example.com".into(),
            rtype: 1,
            ttl: 60,
            data: "1.2.3.4".into(),
        };
        let resp = build_response(&parsed, &[ans], 0);
        assert_eq!(&resp[0..2], &[0x12, 0x34]);
        assert_eq!(u16::from_be_bytes([resp[6], resp[7]]), 1); // ANCOUNT
        assert!(resp.ends_with(&[1, 2, 3, 4]));
    }

    #[test]
    fn cname_chain_keeps_full_names() {
        let mut q = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
        q.extend_from_slice(&[3, b'a', b'b', b'c', 0]);
        q.extend_from_slice(&1u16.to_be_bytes());
        q.extend_from_slice(&1u16.to_be_bytes());
        let parsed = parse_query(&q).unwrap();
        let answers = vec![
            DnsAnswer {
                name: "abc".into(),
                rtype: 5,
                ttl: 60,
                data: "def.example.com".into(),
            },
            DnsAnswer {
                name: "def.example.com".into(),
                rtype: 1,
                ttl: 60,
                data: "5.6.7.8".into(),
            },
        ];
        let resp = build_response(&parsed, &answers, 0);
        assert_eq!(u16::from_be_bytes([resp[6], resp[7]]), 2);
        // Имя второй записи пишется полностью (иначе цепочка CNAME ломается).
        assert!(resp.windows(12).any(|w| w == b"\x03def\x07example"));
        assert!(resp.ends_with(&[5, 6, 7, 8]));
    }
}
