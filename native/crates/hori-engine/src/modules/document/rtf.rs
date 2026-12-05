use super::*;
pub(super) fn write(text: &str) -> String {
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\uc1 ");
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\par\n"),
            '\t' => out.push_str("\\tab "),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{}?", *unit as i16));
                }
            }
        }
    }
    out.push('}');
    out
}
pub(super) fn read(input: &[u8]) -> Result<String, EngineError> {
    if !input.starts_with(b"{\\rtf") {
        return Err(invalid("Missing RTF header"));
    }
    let mut stack = Vec::new();
    let mut ignored = false;
    let mut uc = 1usize;
    let mut skip = 0usize;
    let mut units = Vec::<u16>::new();
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        i += 1;
        match b {
            b'{' => {
                if stack.len() >= 256 {
                    return Err(invalid("RTF nesting limit exceeded"));
                }
                stack.push((ignored, uc));
            }
            b'}' => {
                let state = stack
                    .pop()
                    .ok_or_else(|| invalid("Unbalanced RTF groups"))?;
                ignored = state.0;
                uc = state.1;
            }
            b'\\' => {
                if i >= input.len() {
                    return Err(invalid("Truncated RTF escape"));
                }
                let c = input[i];
                i += 1;
                if c == b'*' {
                    ignored = true;
                    continue;
                }
                if matches!(c, b'\\' | b'{' | b'}') {
                    if skip > 0 {
                        skip -= 1;
                    } else if !ignored {
                        units.push(c as u16);
                    }
                    continue;
                }
                if c == b'\'' {
                    if i + 2 > input.len() {
                        return Err(invalid("Truncated RTF hex escape"));
                    }
                    let h = std::str::from_utf8(&input[i..i + 2]).map_err(parse_error)?;
                    let value = u8::from_str_radix(h, 16).map_err(parse_error)?;
                    i += 2;
                    if skip > 0 {
                        skip -= 1;
                    } else if !ignored {
                        let bytes = [value];
                        units.extend(encoding_rs::WINDOWS_1252.decode(&bytes).0.encode_utf16());
                    }
                    continue;
                }
                if !c.is_ascii_alphabetic() {
                    if !ignored && c == b'~' {
                        units.push(0xa0);
                    }
                    continue;
                }
                let start = i - 1;
                while i < input.len() && input[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = std::str::from_utf8(&input[start..i]).map_err(parse_error)?;
                let start = i;
                if i < input.len() && input[i] == b'-' {
                    i += 1;
                }
                while i < input.len() && input[i].is_ascii_digit() {
                    i += 1;
                }
                let num = if start < i {
                    Some(
                        std::str::from_utf8(&input[start..i])
                            .map_err(parse_error)?
                            .parse::<i32>()
                            .map_err(parse_error)?,
                    )
                } else {
                    None
                };
                if i < input.len() && input[i] == b' ' {
                    i += 1;
                }
                match word {
                    "bin" | "object" => {
                        return Err(unsupported("RTF binary/embedded objects are not supported"))
                    }
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header"
                    | "footer" | "fldinst" => ignored = true,
                    "ansicpg" if num != Some(1252) => {
                        return Err(unsupported(
                            "RTF supports ANSI code page 1252 and Unicode escapes",
                        ))
                    }
                    "uc" => {
                        uc = num
                            .unwrap_or(1)
                            .try_into()
                            .map_err(|_| invalid("Invalid RTF fallback count"))?;
                        if uc > 16 {
                            return Err(invalid("RTF fallback limit exceeded"));
                        }
                    }
                    "u" if !ignored => {
                        let n = num.ok_or_else(|| invalid("Missing RTF Unicode value"))?;
                        if !(-32768..=65535).contains(&n) {
                            return Err(invalid("Invalid RTF Unicode value"));
                        }
                        units.push(n as u16);
                        skip = uc;
                    }
                    "par" | "line" if !ignored => units.push(10),
                    "tab" if !ignored => units.push(9),
                    _ => {}
                }
            }
            b'\r' | b'\n' => {}
            _ => {
                if skip > 0 {
                    skip -= 1;
                } else if !ignored {
                    let bytes = [b];
                    units.extend(encoding_rs::WINDOWS_1252.decode(&bytes).0.encode_utf16());
                }
            }
        }
    }
    if !stack.is_empty() {
        return Err(invalid("Unbalanced RTF groups"));
    }
    String::from_utf16(&units).map_err(parse_error)
}
