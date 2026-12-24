use super::convert::parse_json;
use super::*;
use base64::engine::{
    DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose as gp,
};
use base64::{Engine, alphabet};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::io::{Read, Write};

const BOTH: &[&str] = &["Encode", "Decode"];

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "base64",
        name: "Base64 text",
        group: "Encode & decode",
        about: "Encode text or a file as Base64, or decode it back.",
        keywords: "b64 url safe binary",
        inputs: &[input("Input", "")],
        opts: &[
            choice("mode", "Mode", BOTH),
            toggle("url-safe", "URL-safe", false),
            toggle("wrap", "Wrap at 76 characters", false),
        ],
        run: base64_text,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "base64-image",
        name: "Base64 image",
        group: "Encode & decode",
        about: "Turn an image into a data URI, or preview one.",
        keywords: "data uri picture png jpeg css",
        inputs: &[input("Data URI or Base64, or open an image", "")],
        opts: &[],
        run: base64_image,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "url",
        name: "URL",
        group: "Encode & decode",
        about: "Percent-encode or decode text for use in a URL.",
        keywords: "percent uri query string escape",
        inputs: &[input("Input", "")],
        opts: &[
            choice("mode", "Mode", BOTH),
            choice(
                "scope",
                "Encode as",
                &["Component", "Whole URL", "Form value"],
            ),
        ],
        run: url,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "html",
        name: "HTML entities",
        group: "Encode & decode",
        about: "Escape text for HTML, or turn entities back into characters.",
        keywords: "escape amp lt gt xml",
        inputs: &[input("Input", "")],
        opts: &[choice("mode", "Mode", BOTH)],
        run: html,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "gzip",
        name: "GZip",
        group: "Encode & decode",
        about: "Compress to GZip shown as Base64, or decompress Base64 or a .gz file.",
        keywords: "compress decompress gz deflate",
        inputs: &[input("Input", "")],
        opts: &[choice("mode", "Mode", &["Compress", "Decompress"])],
        run: gzip,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "jwt",
        name: "JWT",
        group: "Encode & decode",
        about: "Read a JSON Web Token and check its HMAC signature, or sign a payload.",
        keywords: "json web token bearer oauth claims",
        inputs: &[input("Token, or JSON payload when signing", "")],
        opts: &[
            choice("mode", "Mode", &["Decode", "Sign"]),
            choice("algorithm", "Sign with", &["HS256", "HS384", "HS512"]),
            Opt {
                id: "secret",
                label: "Secret",
                kind: Kind::Secret,
            },
            toggle("secret-base64", "Secret is Base64", false),
        ],
        run: jwt,
        runs_empty: false,
        secret: true,
    },
    Tool {
        id: "certificate",
        name: "Certificate",
        group: "Encode & decode",
        about: "Read the details of X.509 certificates in PEM or DER form.",
        keywords: "x509 ssl tls pem crt der https",
        inputs: &[input("PEM certificate, or open a file", "")],
        opts: &[],
        run: certificate,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "qr",
        name: "QR code",
        group: "Encode & decode",
        about: "Make a QR code from text, or open an image to read one.",
        keywords: "barcode scan",
        inputs: &[input("Text, or open an image to read", "")],
        opts: &[choice(
            "level",
            "Error correction",
            &["Medium", "Low", "Quartile", "High"],
        )],
        run: qr,
        runs_empty: false,
        secret: false,
    },
];

/// Accepts either alphabet, with or without padding or line breaks.
pub(crate) fn b64_decode(t: &str) -> Res<Vec<u8>> {
    let s: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    let a = if s.contains(['-', '_']) {
        &alphabet::URL_SAFE
    } else {
        &alphabet::STANDARD
    };
    GeneralPurpose::new(
        a,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    )
    .decode(s)
    .map_err(|e| format!("Not valid Base64: {e}"))
}

fn base64_text(i: &Input) -> Res {
    if i.get("mode") == "Decode" {
        return Ok(Output::from_bytes(b64_decode(&i.text()?)?));
    }
    let b = i.bytes()?;
    let s = if i.on("url-safe") {
        gp::URL_SAFE_NO_PAD.encode(b)
    } else {
        gp::STANDARD.encode(b)
    };
    let s = if i.on("wrap") {
        s.as_bytes()
            .chunks(76)
            .map(|c| std::str::from_utf8(c).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        s
    };
    Ok(Output::text(s, ""))
}

fn base64_image(i: &Input) -> Res {
    let describe = |b: &[u8]| -> Res<(image::ImageFormat, String)> {
        let f = image::guess_format(b)
            .map_err(|_| "This isn't a PNG, JPEG, WebP, GIF or BMP image.")?;
        let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(b), f)
            .into_dimensions()
            .map_err(|e| format!("The image is damaged: {e}"))?;
        Ok((
            f,
            format!("{}, {w} × {h}, {} bytes", f.to_mime_type(), b.len()),
        ))
    };
    if let Data::File(_) = i.a {
        let b = i.bytes()?;
        let (f, note) = describe(&b)?;
        return Ok(Output {
            text: format!(
                "data:{};base64,{}",
                f.to_mime_type(),
                gp::STANDARD.encode(&b)
            ),
            image: Some(b),
            note,
            ..Default::default()
        });
    }
    let t = i.text()?;
    let t = t.trim();
    let body = if t.starts_with("data:") {
        t.split_once(";base64,")
            .ok_or("This data URI isn't Base64.")?
            .1
    } else {
        t
    };
    let b = b64_decode(body)?;
    let (_, note) = describe(&b)?;
    Ok(Output {
        image: Some(b.clone()),
        bytes: Some(b),
        note,
        ..Default::default()
    })
}

fn url(i: &Input) -> Res {
    use percent_encoding::*;
    const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    const WHOLE: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'<')
        .add(b'>')
        .add(b'`')
        .add(b'{')
        .add(b'}')
        .add(b'|')
        .add(b'\\')
        .add(b'^');
    let t = i.text()?;
    let scope = i.get("scope");
    if i.get("mode") == "Decode" {
        let t = if scope == "Form value" {
            t.replace('+', " ")
        } else {
            t
        };
        return Ok(Output::from_bytes(percent_decode_str(&t).collect()));
    }
    Ok(Output::text(
        match scope {
            "Whole URL" => utf8_percent_encode(&t, WHOLE).to_string(),
            "Form value" => utf8_percent_encode(&t, COMPONENT)
                .to_string()
                .replace("%20", "+"),
            _ => utf8_percent_encode(&t, COMPONENT).to_string(),
        },
        "",
    ))
}

fn html(i: &Input) -> Res {
    let t = i.text()?;
    Ok(if i.get("mode") == "Decode" {
        Output::text(html_escape::decode_html_entities(&t), "")
    } else {
        Output::text(
            t.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&#39;"),
            "",
        )
    })
}

fn gzip(i: &Input) -> Res {
    if i.get("mode") == "Compress" {
        let b = i.bytes()?;
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(&b).map_err(|e| e.to_string())?;
        let z = e.finish().map_err(|e| e.to_string())?;
        let note = format!("{} bytes to {} bytes", b.len(), z.len());
        return Ok(Output {
            text: gp::STANDARD.encode(&z),
            bytes: Some(z),
            note,
            ..Default::default()
        });
    }
    let raw = match &i.a {
        Data::File(_) => i.bytes()?,
        Data::Text(t) => b64_decode(t)?,
    };
    let mut out = Vec::new();
    // Bounded, so that a small malicious file can't fill the memory.
    flate2::read::MultiGzDecoder::new(&raw[..])
        .take(MAX_FILE + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("Not valid GZip data: {e}"))?;
    if out.len() as u64 > MAX_FILE {
        return Err("The decompressed data is larger than 64 MB.".into());
    }
    let n = out.len();
    let mut o = Output::from_bytes(out);
    if o.note.is_empty() {
        o.note = format!("{} bytes to {n} bytes", raw.len());
    }
    Ok(o)
}

macro_rules! mac {
    ($h:ty, $k:expr, $m:expr) => {{
        let mut m = <Hmac<$h>>::new_from_slice($k).map_err(|e| e.to_string())?;
        m.update($m);
        m
    }};
}

fn jwt(i: &Input) -> Res {
    let secret = i.get("secret");
    let key = if i.on("secret-base64") {
        b64_decode(secret)?
    } else {
        secret.as_bytes().to_vec()
    };
    let t = i.text()?;
    if i.get("mode") == "Sign" {
        if key.is_empty() {
            return Err("Enter a secret to sign with.".into());
        }
        let payload = parse_json(&t)?;
        if !payload.is_object() {
            return Err("The payload must be a JSON object.".into());
        }
        let alg = i.get("algorithm");
        let e = |s: String| gp::URL_SAFE_NO_PAD.encode(s);
        let body = format!(
            "{}.{}",
            e(format!("{{\"alg\":\"{alg}\",\"typ\":\"JWT\"}}")),
            e(payload.to_string())
        );
        let sig = match alg {
            "HS384" => mac!(Sha384, &key, body.as_bytes())
                .finalize()
                .into_bytes()
                .to_vec(),
            "HS512" => mac!(Sha512, &key, body.as_bytes())
                .finalize()
                .into_bytes()
                .to_vec(),
            _ => mac!(Sha256, &key, body.as_bytes())
                .finalize()
                .into_bytes()
                .to_vec(),
        };
        return Ok(Output::text(
            format!("{body}.{}", gp::URL_SAFE_NO_PAD.encode(sig)),
            "",
        ));
    }
    let t = t.trim();
    let t = t.strip_prefix("Bearer ").unwrap_or(t).trim();
    let p: Vec<&str> = t.split('.').collect();
    if p.len() != 3 {
        return Err("A token has three parts separated by dots.".into());
    }
    let part = |s: &str, n: &str| {
        b64_decode(s)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .ok_or(format!("The {n} isn't valid."))
    };
    let (head, body) = (part(p[0], "header")?, part(p[1], "payload")?);
    let sig = b64_decode(p[2]).map_err(|_| "The signature isn't valid Base64.")?;
    let alg = head["alg"].as_str().unwrap_or("none").to_string();
    let msg = &t.as_bytes()[..p[0].len() + 1 + p[1].len()];
    let state = if key.is_empty() {
        "Not checked: enter the secret".to_string()
    } else {
        // Constant-time comparison, from the hmac library.
        let ok = match alg.as_str() {
            "HS256" => Some(mac!(Sha256, &key, msg).verify_slice(&sig).is_ok()),
            "HS384" => Some(mac!(Sha384, &key, msg).verify_slice(&sig).is_ok()),
            "HS512" => Some(mac!(Sha512, &key, msg).verify_slice(&sig).is_ok()),
            _ => None,
        };
        match ok {
            Some(true) => "Valid".into(),
            Some(false) => "Does not match".into(),
            None => format!("Can't check {alg}, only HS256, HS384 and HS512"),
        }
    };
    let mut rows = vec![("Signature".to_string(), state), ("Algorithm".into(), alg)];
    for (k, l) in [("iat", "Issued"), ("nbf", "Valid from"), ("exp", "Expires")] {
        if let Some(d) = body[k]
            .as_f64()
            .and_then(|n| chrono::DateTime::from_timestamp(n as i64, 0))
        {
            let past = if k == "exp" && d < chrono::Utc::now() {
                " (expired)"
            } else {
                ""
            };
            rows.push((
                l.into(),
                format!("{}{past}", d.format("%Y-%m-%d %H:%M:%S UTC")),
            ));
        }
    }
    let both = serde_json::json!({ "header": head, "payload": body });
    Ok(Output {
        rows,
        text: serde_json::to_string_pretty(&both).map_err(|e| e.to_string())?,
        lang: "json",
        ..Default::default()
    })
}

fn certificate(i: &Input) -> Res {
    use x509_parser::prelude::*;
    let raw = i.bytes()?;
    let mut ders = Vec::new();
    if raw.windows(11).any(|w| w == b"-----BEGIN ") {
        for p in Pem::iter_from_buffer(&raw) {
            let p = p.map_err(|e| format!("Not valid PEM: {e}"))?;
            if p.label.ends_with("CERTIFICATE") {
                ders.push(p.contents);
            }
        }
    } else {
        ders.push(if matches!(i.a, Data::File(_)) {
            raw
        } else {
            b64_decode(&i.text()?)?
        });
    }
    if ders.is_empty() {
        return Err("There is no certificate in this input.".into());
    }
    let many = ders.len() > 1;
    let mut rows = Vec::new();
    for (n, der) in ders.iter().enumerate() {
        let (_, c) = X509Certificate::from_der(der).map_err(|_| "Not a certificate I can read.")?;
        let pre = if many {
            format!("{}. ", n + 1)
        } else {
            String::new()
        };
        let mut add = |k: &str, v: String| {
            if !v.is_empty() {
                rows.push((format!("{pre}{k}"), v))
            }
        };
        add("Subject", c.subject().to_string());
        add(
            "Issuer",
            if c.subject() == c.issuer() {
                format!("{} (self-signed)", c.issuer())
            } else {
                c.issuer().to_string()
            },
        );
        let date = |t: ASN1Time| {
            chrono::DateTime::from_timestamp(t.timestamp(), 0).map_or(String::new(), |d| {
                d.format("%Y-%m-%d %H:%M:%S UTC").to_string()
            })
        };
        let v = c.validity();
        let now = chrono::Utc::now().timestamp();
        add(
            "Valid from",
            date(v.not_before)
                + if v.not_before.timestamp() > now {
                    " (not yet valid)"
                } else {
                    ""
                },
        );
        let left = (v.not_after.timestamp() - now) / 86400;
        add(
            "Valid until",
            date(v.not_after)
                + &if v.not_after.timestamp() < now {
                    " (expired)".to_string()
                } else {
                    format!(" ({left} days left)")
                },
        );
        if let Ok(Some(s)) = c.subject_alternative_name() {
            add(
                "Alternative names",
                s.value
                    .general_names
                    .iter()
                    .map(|g| match g {
                        GeneralName::DNSName(d) => d.to_string(),
                        GeneralName::RFC822Name(d) => d.to_string(),
                        GeneralName::URI(d) => d.to_string(),
                        GeneralName::IPAddress(b) => match b.len() {
                            4 => std::net::Ipv4Addr::from(
                                <[u8; 4]>::try_from(*b).unwrap_or_default(),
                            )
                            .to_string(),
                            16 => std::net::Ipv6Addr::from(
                                <[u8; 16]>::try_from(*b).unwrap_or_default(),
                            )
                            .to_string(),
                            _ => hex(b),
                        },
                        o => format!("{o}"),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        use x509_parser::public_key::PublicKey;
        add(
            "Public key",
            match c.public_key().parsed() {
                Ok(PublicKey::RSA(k)) => format!("RSA, {} bits", k.key_size()),
                Ok(PublicKey::EC(k)) => format!("Elliptic curve, {} bits", k.key_size()),
                _ => format!("Algorithm {}", c.public_key().algorithm.algorithm),
            },
        );
        let oid = &c.signature_algorithm.algorithm;
        add(
            "Signature algorithm",
            x509_parser::objects::oid2sn(oid, x509_parser::objects::oid_registry())
                .map_or(oid.to_string(), str::to_string),
        );
        add(
            "Certificate authority",
            if c.is_ca() { "Yes" } else { "No" }.into(),
        );
        add("Serial number", c.raw_serial_as_string());
        add("SHA-256 fingerprint", hex(Sha256::digest(der)));
        add("SHA-1 fingerprint", hex(sha1::Sha1::digest(der)));
    }
    Ok(Output::rows(rows).note(if many {
        format!("{} certificates", ders.len())
    } else {
        String::new()
    }))
}

fn qr(i: &Input) -> Res {
    use qrcode::{Color, EcLevel, QrCode};
    if let Data::File(_) = i.a {
        let b = i.bytes()?;
        let mut r = image::ImageReader::new(std::io::Cursor::new(&b))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut lim = image::Limits::default();
        lim.max_image_width = Some(12_000);
        lim.max_image_height = Some(12_000);
        r.limits(lim);
        // Transparent areas count as white, as they would on a page.
        let img = r
            .decode()
            .map_err(|e| format!("Can't read this image: {e}"))?
            .to_luma_alpha8();
        let (w, h) = img.dimensions();
        let mut p = rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, |x, y| {
            let [l, a] = img.get_pixel(x as u32, y as u32).0;
            ((l as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8
        });
        let found: Vec<String> = p
            .detect_grids()
            .iter()
            .filter_map(|g| g.decode().ok())
            .map(|d| d.1)
            .collect();
        if found.is_empty() {
            return Err("No readable QR code in this image.".into());
        }
        let note = if found.len() == 1 {
            "1 code found".into()
        } else {
            format!("{} codes found", found.len())
        };
        return Ok(Output::text(found.join("\n"), "").note(note));
    }
    let lvl = match i.get("level") {
        "Low" => EcLevel::L,
        "Quartile" => EcLevel::Q,
        "High" => EcLevel::H,
        _ => EcLevel::M,
    };
    let c = QrCode::with_error_correction_level(i.text()?, lvl)
        .map_err(|_| "This is too much text for one QR code.")?;
    let (w, cols) = (c.width(), c.to_colors());
    const SCALE: usize = 10;
    let side = ((w + 8) * SCALE) as u32;
    let img = image::GrayImage::from_fn(side, side, |x, y| {
        let (x, y) = (x as usize / SCALE, y as usize / SCALE);
        let dark = (4..w + 4).contains(&x)
            && (4..w + 4).contains(&y)
            && cols[(y - 4) * w + x - 4] == Color::Dark;
        image::Luma([if dark { 0 } else { 255 }])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let png = png.into_inner();
    Ok(Output {
        image: Some(png.clone()),
        bytes: Some(png),
        note: format!("{w} × {w} modules"),
        ..Default::default()
    })
}
