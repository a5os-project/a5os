//! Finds the server name in the first message of a TLS connection.

#[derive(Debug, PartialEq)]
pub enum Hello {
    Partial,
    Name(String),
    Invalid,
}

pub fn server_name(data: &[u8]) -> Hello {
    let mut message = Vec::new();
    let mut rest = data;
    // The message can span several records.
    loop {
        if message.len() >= 4 {
            let length = usize::from(message[1]) << 16 | number(&message[2..4]);
            if message[0] != 1 {
                return Hello::Invalid;
            }
            if message.len() >= 4 + length {
                message.truncate(4 + length);
                return find(&message[4..]).map_or(Hello::Invalid, Hello::Name);
            }
        }
        match rest {
            [] | [22] | [22, 3] | [22, 3, _] | [22, 3, _, _] => return Hello::Partial,
            [22, 3, _, a, b, after @ ..] => {
                let length = number(&[*a, *b]);
                if length == 0 {
                    return Hello::Invalid;
                }
                message.extend(&after[..length.min(after.len())]);
                if after.len() < length {
                    // Wait for complete records, unless the message already ended.
                    rest = &[];
                    if message.len() < 4 {
                        return Hello::Partial;
                    }
                } else {
                    rest = &after[length..];
                }
            }
            _ => return Hello::Invalid,
        }
    }
}

fn number(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b))
}

/// Takes a value that starts with its own length.
fn take<'a>(data: &mut &'a [u8], width: usize) -> Option<&'a [u8]> {
    let (length, rest) = data.split_at_checked(width)?;
    let (value, rest) = rest.split_at_checked(number(length))?;
    *data = rest;
    Some(value)
}

fn find(hello: &[u8]) -> Option<String> {
    // Version and random number come first.
    let mut rest = hello.get(34..)?;
    take(&mut rest, 1)?;
    take(&mut rest, 2)?;
    take(&mut rest, 1)?;
    let mut extensions = take(&mut rest, 2)?;
    let mut found = None;
    while !extensions.is_empty() {
        let (kind, after) = extensions.split_at_checked(2)?;
        extensions = after;
        let mut value = take(&mut extensions, 2)?;
        if kind == [0, 0] {
            let mut names = take(&mut value, 2)?;
            let (kind, after) = names.split_first()?;
            names = after;
            let name = take(&mut names, 2)?;
            // A server could read a second name instead of the one checked here.
            if *kind != 0 || !names.is_empty() || !value.is_empty() || found.is_some() {
                return None;
            }
            found = Some(String::from_utf8(name.to_vec()).ok()?);
        }
    }
    found
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn sized(width: usize, data: &[u8]) -> Vec<u8> {
        let length = (data.len() as u32).to_be_bytes();
        [&length[4 - width..], data].concat()
    }

    fn name_extension(name: &str) -> Vec<u8> {
        let entry = [&[0][..], &sized(2, name.as_bytes())].concat();
        [&[0, 0][..], &sized(2, &sized(2, &entry))].concat()
    }

    fn message(extensions: &[u8]) -> Vec<u8> {
        let mut body = vec![3, 3];
        body.extend([7; 32]);
        body.extend(sized(1, &[9; 32]));
        body.extend(sized(2, &[0x13, 1]));
        body.extend(sized(1, &[0]));
        body.extend(sized(2, extensions));
        [&[1][..], &sized(3, &body)].concat()
    }

    pub fn hello(name: Option<&str>) -> Vec<u8> {
        let mut extensions = vec![0, 43, 0, 3, 2, 3, 4];
        extensions.extend(name.map(name_extension).unwrap_or_default());
        [&[22, 3, 1][..], &sized(2, &message(&extensions))].concat()
    }

    #[test]
    fn names_are_found_only_in_complete_messages() {
        let data = hello(Some("api.example.com"));
        let name = Hello::Name("api.example.com".into());
        assert_eq!(server_name(&data), name);
        assert_eq!(server_name(&[&data[..], b"early data"].concat()), name);
        for end in 0..data.len() {
            assert_eq!(server_name(&data[..end]), Hello::Partial, "{end}");
        }
        let mut split = Vec::new();
        for part in message(&name_extension("api.example.com")).chunks(20) {
            split.extend([22, 3, 3]);
            split.extend(sized(2, part));
        }
        assert_eq!(server_name(&split), name);
    }

    #[test]
    fn missing_double_or_malformed_names_are_invalid() {
        let double = [
            name_extension("a.example.com"),
            name_extension("b.example.com"),
        ]
        .concat();
        let record = |message: &[u8]| [&[22, 3, 1][..], &sized(2, message)].concat();
        for data in [
            hello(None),
            record(&message(&double)),
            record(&[2, 0, 0, 0]),
            record(&[1, 0, 0, 3, 1, 2, 3]),
            b"GET / HTTP/1.1\r\n".to_vec(),
            b"SSH-2.0-OpenSSH\r\n".to_vec(),
            vec![22, 3, 1, 0, 0],
        ] {
            assert_eq!(server_name(&data), Hello::Invalid, "{data:?}");
        }
        // Damage must never panic.
        let data = hello(Some("api.example.com"));
        for index in 0..data.len() {
            for value in [0, 1, 127, 255] {
                let mut changed = data.clone();
                changed[index] = value;
                server_name(&changed);
            }
        }
    }
}
