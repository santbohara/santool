use super::*;
use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::io::Read;

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "uuid",
        name: "UUID",
        group: "Generate",
        about: "Generate unique identifiers. Version 1 uses a random node, never your hardware address.",
        keywords: "guid identifier random",
        inputs: &[],
        opts: &[
            choice(
                "version",
                "Version",
                &["4 (random)", "7 (time-ordered)", "1 (time-based)"],
            ),
            number("count", "How many", 5, 1, 10_000),
            toggle("hyphens", "Hyphens", true),
            toggle("uppercase", "Uppercase", false),
        ],
        run: uuid,
        runs_empty: true,
        secret: false,
    },
    Tool {
        id: "password",
        name: "Password",
        group: "Generate",
        about: "Generate strong passwords with your computer's secure random source.",
        keywords: "random secret passphrase token",
        inputs: &[],
        opts: &[
            number("length", "Length", 20, 4, 512),
            number("count", "How many", 5, 1, 1000),
            toggle("lower", "a–z", true),
            toggle("upper", "A–Z", true),
            toggle("digits", "0–9", true),
            toggle("symbols", "Symbols", true),
            toggle("clear", "Avoid look-alikes", false),
        ],
        run: password,
        runs_empty: true,
        secret: true,
    },
    Tool {
        id: "hash",
        name: "Hash and checksum",
        group: "Generate",
        about: "Hash text or a file of any size, and compare it with an expected checksum.",
        keywords: "md5 sha1 sha256 sha384 sha512 hmac digest verify",
        inputs: &[input("Text, or open a file", "")],
        opts: &[
            entry("expected", "Expected checksum", "", "Paste to compare"),
            Opt {
                id: "key",
                label: "HMAC key",
                kind: Kind::Secret,
            },
            toggle("uppercase", "Uppercase", false),
        ],
        run: hash,
        runs_empty: false,
        secret: false,
    },
];

pub(super) fn random<const N: usize>() -> Res<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|e| format!("The secure random source failed: {e}"))?;
    Ok(b)
}

/// A uniform number below n, without the bias of a plain remainder.
fn below(n: usize) -> Res<usize> {
    let n = n as u32;
    let limit = u32::MAX - u32::MAX % n;
    loop {
        let v = u32::from_le_bytes(random()?);
        if v < limit {
            return Ok((v % n) as usize);
        }
    }
}

fn uuid(i: &Input) -> Res {
    let mut list = Vec::new();
    let mut node: [u8; 6] = random()?;
    node[0] |= 1; // marks the node as random, as RFC 9562 asks
    for _ in 0..i.num("count").clamp(1, 10_000) {
        let u = match i.get("version").as_bytes().first() {
            Some(b'7') => uuid::Uuid::now_v7(),
            Some(b'1') => uuid::Uuid::now_v1(&node),
            _ => uuid::Uuid::from_bytes(
                uuid::Builder::from_random_bytes(random()?)
                    .into_uuid()
                    .into_bytes(),
            ),
        };
        let s = if i.on("hyphens") {
            u.hyphenated().to_string()
        } else {
            u.simple().to_string()
        };
        list.push(if i.on("uppercase") {
            s.to_uppercase()
        } else {
            s
        });
    }
    Ok(Output::text(list.join("\n"), ""))
}

fn password(i: &Input) -> Res {
    let sets: Vec<Vec<char>> = [
        ("lower", "abcdefghijklmnopqrstuvwxyz"),
        ("upper", "ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        ("digits", "0123456789"),
        ("symbols", "!@#$%^&*()-_=+[]{};:,.?/"),
    ]
    .iter()
    .filter(|(k, _)| i.on(k))
    .map(|(_, s)| {
        s.chars()
            .filter(|c| !(i.on("clear") && "Il1O0o".contains(*c)))
            .collect()
    })
    .collect();
    if sets.is_empty() {
        return Err("Choose at least one kind of character.".into());
    }
    let pool: Vec<char> = sets.concat();
    let len = i.num("length").clamp(4, 512) as usize;
    let mut list = Vec::new();
    for _ in 0..i.num("count").clamp(1, 1000) {
        // Redraw until every chosen kind is present: keeps all valid passwords equally likely.
        loop {
            let p: Vec<char> = (0..len)
                .map(|_| Ok(pool[below(pool.len())?]))
                .collect::<Res<_>>()?;
            if sets.iter().all(|s| p.iter().any(|c| s.contains(c))) {
                list.push(p.into_iter().collect::<String>());
                break;
            }
        }
    }
    let bits = (len as f64 * (pool.len() as f64).log2()) as u32;
    Ok(Output::text(list.join("\n"), "").note(format!("About {bits} bits of entropy each")))
}

fn hash(i: &Input) -> Res {
    let mut src: Box<dyn Read> = match &i.a {
        Data::Text(t) => Box::new(std::io::Cursor::new(t.clone().into_bytes())),
        Data::File(p) => {
            Box::new(std::fs::File::open(p).map_err(|e| format!("Can't open the file: {e}"))?)
        }
    };
    let key = i.get("key").as_bytes();
    let mut buf = vec![0; 1 << 18];
    let mut size = 0u64;
    let mut read = |buf: &mut [u8]| -> Res<usize> {
        let n = src
            .read(buf)
            .map_err(|e| format!("Can't read the file: {e}"))?;
        size += n as u64;
        Ok(n)
    };
    macro_rules! all {
        ($new:ident, $fin:ident) => {{
            let (mut a, mut b, mut c, mut d, mut e) = (
                $new!(Md5),
                $new!(Sha1),
                $new!(Sha256),
                $new!(Sha384),
                $new!(Sha512),
            );
            loop {
                let n = read(&mut buf)?;
                if n == 0 {
                    break;
                }
                let p = &buf[..n];
                // One thread per hash: a large file takes as long as the slowest one.
                if n > 1 << 16 {
                    std::thread::scope(|s| {
                        s.spawn(|| {
                            a.update(p);
                            b.update(p);
                        });
                        s.spawn(|| c.update(p));
                        s.spawn(|| d.update(p));
                        e.update(p);
                    });
                } else {
                    a.update(p);
                    b.update(p);
                    c.update(p);
                    d.update(p);
                    e.update(p);
                }
            }
            vec![
                ("MD5", $fin!(a)),
                ("SHA-1", $fin!(b)),
                ("SHA-256", $fin!(c)),
                ("SHA-384", $fin!(d)),
                ("SHA-512", $fin!(e)),
            ]
        }};
    }
    macro_rules! plain {
        ($t:ty) => {
            <$t>::new()
        };
    }
    macro_rules! keyed {
        ($t:ty) => {
            <Hmac<$t> as KeyInit>::new_from_slice(key).map_err(|e| e.to_string())?
        };
    }
    macro_rules! end {
        ($x:expr) => {
            hex($x.finalize())
        };
    }
    macro_rules! end_mac {
        ($x:expr) => {
            hex(Mac::finalize($x).into_bytes())
        };
    }
    let sums = if key.is_empty() {
        all!(plain, end)
    } else {
        all!(keyed, end_mac)
    };
    let want: String = i
        .get("expected")
        .chars()
        .filter(char::is_ascii_hexdigit)
        .collect::<String>()
        .to_lowercase();
    let note = if i.get("expected").trim().is_empty() {
        format!("{size} bytes")
    } else {
        match sums.iter().find(|s| s.1 == want) {
            Some(s) => format!("Matches: {}", s.0),
            None => "Does not match any of these".into(),
        }
    };
    Ok(Output::rows(
        sums.into_iter()
            .map(|(n, h)| {
                (
                    if key.is_empty() {
                        n.to_string()
                    } else {
                        format!("HMAC {n}")
                    },
                    if i.on("uppercase") {
                        h.to_uppercase()
                    } else {
                        h
                    },
                )
            })
            .collect(),
    )
    .note(note))
}
