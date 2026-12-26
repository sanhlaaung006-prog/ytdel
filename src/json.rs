// Minimal JSON reader — enough for `yt-dlp -J` output. No dependencies.
#[derive(Clone, Debug)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    pub fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.iter().find(|(kk, _)| kk == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str_of(&self) -> String {
        match self {
            J::Str(s) => s.clone(),
            J::Num(n) => trim_num(*n),
            J::Bool(b) => b.to_string(),
            _ => String::new(),
        }
    }
    pub fn opt_str(&self, k: &str) -> String {
        self.get(k).map(|v| v.str_of()).unwrap_or_default()
    }
    pub fn num_of(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            J::Str(s) => s.parse().unwrap_or(0.0),
            _ => 0.0,
        }
    }
    pub fn opt_num(&self, k: &str) -> f64 {
        self.get(k).map(|v| v.num_of()).unwrap_or(0.0)
    }
    pub fn arr_of(&self, k: &str) -> Vec<J> {
        match self.get(k) {
            Some(J::Arr(a)) => a.clone(),
            _ => Vec::new(),
        }
    }
    pub fn is_truthy(&self) -> bool {
        match self {
            J::Bool(b) => *b,
            J::Null => false,
            J::Num(n) => *n != 0.0,
            J::Str(s) => !s.is_empty(),
            _ => true,
        }
    }
}

fn trim_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

pub fn parse(s: &str) -> Option<J> {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    let v = value(&b, &mut i)?;
    Some(v)
}

fn skip_ws(b: &[char], i: &mut usize) {
    while *i < b.len() && (b[*i] == ' ' || b[*i] == '\n' || b[*i] == '\r' || b[*i] == '\t') {
        *i += 1;
    }
}

fn value(b: &[char], i: &mut usize) -> Option<J> {
    skip_ws(b, i);
    if *i >= b.len() {
        return None;
    }
    match b[*i] {
        '{' => {
            *i += 1;
            let mut m = Vec::new();
            loop {
                skip_ws(b, i);
                if *i >= b.len() {
                    return None;
                }
                if b[*i] == '}' {
                    *i += 1;
                    break;
                }
                if b[*i] == ',' {
                    *i += 1;
                    continue;
                }
                let k = match string(b, i) {
                    Some(k) => k,
                    None => return None,
                };
                skip_ws(b, i);
                if *i < b.len() && b[*i] == ':' {
                    *i += 1;
                }
                let v = value(b, i)?;
                m.push((k, v));
            }
            Some(J::Obj(m))
        }
        '[' => {
            *i += 1;
            let mut a = Vec::new();
            loop {
                skip_ws(b, i);
                if *i >= b.len() {
                    return None;
                }
                if b[*i] == ']' {
                    *i += 1;
                    break;
                }
                if b[*i] == ',' {
                    *i += 1;
                    continue;
                }
                a.push(value(b, i)?);
            }
            Some(J::Arr(a))
        }
        '"' => string(b, i).map(J::Str),
        't' => {
            if b.len() >= *i + 4 {
                *i += 4;
                Some(J::Bool(true))
            } else {
                None
            }
        }
        'f' => {
            if b.len() >= *i + 5 {
                *i += 5;
                Some(J::Bool(false))
            } else {
                None
            }
        }
        'n' => {
            if b.len() >= *i + 4 {
                *i += 4;
                Some(J::Null)
            } else {
                None
            }
        }
        _ => {
            let start = *i;
            while *i < b.len() && (b[*i].is_ascii_digit() || "+-.eE".contains(b[*i])) {
                *i += 1;
            }
            let txt: String = b[start..*i].iter().collect();
            txt.parse::<f64>().ok().map(J::Num)
        }
    }
}

fn string(b: &[char], i: &mut usize) -> Option<String> {
    if *i >= b.len() || b[*i] != '"' {
        return None;
    }
    *i += 1;
    let mut out = String::new();
    while *i < b.len() {
        let c = b[*i];
        *i += 1;
        match c {
            '"' => return Some(out),
            '\\' => {
                if *i >= b.len() {
                    return None;
                }
                let e = b[*i];
                *i += 1;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        if *i + 4 <= b.len() {
                            let hex: String = b[*i..*i + 4].iter().collect();
                            *i += 4;
                            if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            }
                        }
                    }
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o
}
