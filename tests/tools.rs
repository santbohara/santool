use santool::tool::*;
use santool::{cli, detect::detect, tools};

fn go(id: &str, a: &str, o: &[(&'static str, &str)]) -> Res {
    let t = tools::find(id).unwrap();
    let mut i = Input::new(t, a, "");
    for (k, v) in o {
        assert!(t.opts.iter().any(|x| x.id == *k), "{id} has no option {k}");
        if let Kind::Choice(c) = t.opts.iter().find(|x| x.id == *k).unwrap().kind {
            assert!(c.contains(v), "{id} {k}={v}");
        }
        i = i.with(k, v);
    }
    (t.run)(&i)
}
fn txt(id: &str, a: &str, o: &[(&'static str, &str)]) -> String {
    go(id, a, o).unwrap().text
}
fn two(id: &str, a: &str, b: &str, o: &[(&'static str, &str)]) -> Output {
    let t = tools::find(id).unwrap();
    let mut i = Input::new(t, a, b);
    for (k, v) in o {
        i = i.with(k, v);
    }
    (t.run)(&i).unwrap()
}
fn row(o: &Output, k: &str) -> String {
    o.rows
        .iter()
        .find(|r| r.0 == k)
        .unwrap_or_else(|| panic!("no row {k}: {:?}", o.rows))
        .1
        .clone()
}
fn file(name: &str, b: &[u8]) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("santool-test-{}-{name}", std::process::id()));
    std::fs::write(&p, b).unwrap();
    p
}
fn with_file(id: &str, name: &str, b: &[u8], o: &[(&'static str, &str)]) -> Res {
    let t = tools::find(id).unwrap();
    let p = file(name, b);
    let mut i = Input::new(t, "", "");
    for (k, v) in o {
        i = i.with(k, v);
    }
    i.a = Data::File(p.clone());
    let r = (t.run)(&i);
    std::fs::remove_file(p).unwrap();
    r
}

#[test]
fn registry_is_consistent() {
    let mut ids = std::collections::HashSet::new();
    for t in tools::all() {
        assert!(ids.insert(t.id), "duplicate {}", t.id);
        assert!(tools::GROUPS.contains(&t.group));
        assert!(!["gui", "help", "toggle", "view", "color"].contains(&t.id));
        assert!(cli::tool_help(t).contains(t.name));
        // No tool may crash on empty or strange input, whatever its options.
        for s in [
            "",
            "\0",
            "é%",
            "{",
            "<a",
            "'\\",
            "\u{1F600}\\u",
            "-",
            "0x",
            "a\r\n\r\nb",
            "[[[",
            "&#x110000;",
            "=",
            "%f",
            "🎉🎉",
        ] {
            let _ = (t.run)(&Input::new(t, s, s));
            for o in t.opts {
                if let Kind::Choice(c) = o.kind {
                    for v in c {
                        let _ = (t.run)(&Input::new(t, s, s).with(o.id, v));
                    }
                }
                if let Kind::Text { .. } | Kind::Secret = o.kind {
                    let _ = (t.run)(&Input::new(t, s, s).with(o.id, s));
                }
            }
        }
    }
}

#[test]
fn json_keeps_values_exactly() {
    let src =
        r#"{"b":12345678901234567890123,"a":1.10,"a":[],"s":"x\"\u00e9{,}","n":{"k":[1,{}]}}"#;
    let out = txt("json", src, &[]);
    assert_eq!(
        out,
        "{\n  \"b\": 12345678901234567890123,\n  \"a\": 1.10,\n  \"a\": [],\n  \"s\": \"x\\\"\\u00e9{,}\",\n  \"n\": {\n    \"k\": [\n      1,\n      {}\n    ]\n  }\n}"
    );
    assert_eq!(txt("json", &out, &[("indent", "Minified")]), src);
    assert_eq!(
        txt(
            "json",
            r#"{"b":1,"a":{"d":1.10,"c":2}}"#,
            &[("sort", "true"), ("indent", "Minified")]
        ),
        r#"{"a":{"c":2,"d":1.10},"b":1}"#
    );
    assert_eq!(txt("json", "[ ]", &[]), "[]");
    assert!(go("json", "{\"a\":}", &[]).unwrap_err().contains("line 1"));
    assert!(go("json", "{} x", &[]).is_err());
}

#[test]
fn yaml_round_trip() {
    let src = r#"{"name":"x: y","n":12345678901234567890123,"f":1.10,"yes":"yes","num":"42","list":[1,[2,3],{"a":null,"b":[]}],"multi":{"t":"one\ntwo\n","u":"  lead\nx"},"e":{},"empty":"","t":true}"#;
    let y = txt("json-yaml", src, &[]);
    assert!(
        y.contains("n: 12345678901234567890123") && y.contains("f: 1.10"),
        "{y}"
    );
    let small = src
        .replace("12345678901234567890123", "123")
        .replace("1.10", "1.5");
    let y = txt("json-yaml", &small, &[]);
    let back = txt("json-yaml", &y, &[("direction", "YAML to JSON")]);
    let p = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    assert_eq!(p(&back), p(&small), "{y}");
    assert_eq!(
        p(&txt("json-yaml", "a: 1\n---\nb: 2", &[])),
        p(r#"[{"a":1},{"b":2}]"#)
    );
    assert_eq!(
        p(&txt("json-yaml", "x: &a {k: 1}\ny:\n  <<: *a\n  z: 2", &[])),
        p(r#"{"x":{"k":1},"y":{"z":2,"k":1}}"#)
    );
    for v in [
        "[[1,2],[3]]",
        "\"a\\nb\"",
        "[\"a\\nb\",{\"k\":\"c\\nd\"}]",
        "[{\"a\":[{\"b\":\"x\\n\\ny\"}]}]",
        "{\"a\\nb\":1}",
    ] {
        let y = txt("json-yaml", v, &[("direction", "JSON to YAML")]);
        assert_eq!(
            p(&txt("json-yaml", &y, &[("direction", "YAML to JSON")])),
            p(v),
            "{y}"
        );
    }
}

#[test]
fn csv_both_ways() {
    let c = txt(
        "json-csv",
        r#"[{"id":1,"n":"a,b"},{"id":2,"x":{"k":1}}]"#,
        &[],
    );
    assert_eq!(c, "id,n,x\n1,\"a,b\",\n2,,\"{\"\"k\"\":1}\"\n");
    let j = txt(
        "json-csv",
        "id;code;ok\n1;007;true\n",
        &[("separator", "Semicolon")],
    );
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v, serde_json::json!([{"id":1,"code":"007","ok":true}]));
    assert!(
        go("json-csv", "a,a\n1,2", &[])
            .unwrap_err()
            .contains("more than once")
    );
}

#[test]
fn timestamps() {
    for (s, z) in [
        ("1700000000", "UTC"),
        ("1700000000000", "UTC"),
        ("2023-11-14T22:13:20Z", "Asia/Tokyo"),
        ("2023-11-15 03:58:20", "Asia/Kathmandu"),
        ("Tue, 14 Nov 2023 22:13:20 +0000", "UTC"),
    ] {
        let o = go("timestamp", s, &[("zone", z)]).unwrap();
        assert_eq!(row(&o, "Unix seconds"), "1700000000", "{s}");
        assert_eq!(row(&o, "UTC"), "2023-11-14T22:13:20Z");
    }
    assert_eq!(
        row(&go("timestamp", "-1.5", &[]).unwrap(), "Unix milliseconds"),
        "-1500"
    );
    assert_eq!(
        row(
            &go("timestamp", "0", &[("zone", "asia/kathmandu")]).unwrap(),
            "ISO 8601"
        ),
        "1970-01-01T05:30:00+05:30"
    );
    assert!(
        go(
            "timestamp",
            "2024-03-10 02:30",
            &[("zone", "America/New_York")]
        )
        .unwrap_err()
        .contains("doesn't exist")
    );
    assert!(go("timestamp", "", &[]).is_ok());
    assert!(go("timestamp", "nonsense", &[]).is_err());
}

#[test]
fn number_bases() {
    let o = go("number-base", "0xFF", &[]).unwrap();
    assert_eq!(
        (row(&o, "Decimal"), row(&o, "Binary"), row(&o, "Octal")),
        ("255".into(), "1111 1111".into(), "377".into())
    );
    assert_eq!(
        row(&go("number-base", "-1,234,567", &[]).unwrap(), "Decimal"),
        "-1,234,567"
    );
    assert_eq!(
        row(
            &go(
                "number-base",
                "340282366920938463463374607431768211456",
                &[("group", "false")]
            )
            .unwrap(),
            "Hexadecimal"
        ),
        "100000000000000000000000000000000"
    );
    assert!(go("number-base", "12", &[("base", "Binary")]).is_err());
    assert!(go("number-base", "129", &[("base", "Octal")]).is_err());
    assert!(go("number-base", "--5", &[]).is_err());
}

#[test]
fn cron_runs() {
    let o = go("cron", "30 9 * * 1-5", &[("count", "3"), ("zone", "UTC")]).unwrap();
    assert_eq!(o.text.lines().count(), 3);
    assert!(
        o.text
            .lines()
            .all(|l| l.contains(" 09:30:00") && !l.starts_with('S')),
        "{}",
        o.text
    );
    assert!(go("cron", "61 * * * *", &[]).is_err());
}

#[test]
fn encoders() {
    assert_eq!(txt("base64", "héllo", &[]), "aMOpbGxv");
    for s in ["aMOpbGxv", "aMOp\nbGxv"] {
        assert_eq!(txt("base64", s, &[("mode", "Decode")]), "héllo");
    }
    assert_eq!(txt("base64", "Zg", &[("mode", "Decode")]), "f");
    assert_eq!(txt("base64", "??>", &[("url-safe", "true")]), "Pz8-");
    assert_eq!(txt("base64", "Pz8-", &[("mode", "Decode")]), "??>");
    assert_eq!(
        go("base64", "/wD/", &[("mode", "Decode")])
            .unwrap()
            .bytes
            .unwrap(),
        [255, 0, 255]
    );
    assert_eq!(txt("url", "a b&c=é/~", &[]), "a%20b%26c%3D%C3%A9%2F~");
    assert_eq!(
        txt(
            "url",
            "https://x.y/a b?q=1&r=%20",
            &[("scope", "Whole URL")]
        ),
        "https://x.y/a%20b?q=1&r=%20"
    );
    assert_eq!(
        txt(
            "url",
            "a+b%20c",
            &[("mode", "Decode"), ("scope", "Form value")]
        ),
        "a b c"
    );
    assert_eq!(
        txt("html", "<a b='c'>&", &[]),
        "&lt;a b=&#39;c&#39;&gt;&amp;"
    );
    assert_eq!(
        txt(
            "html",
            "&lt;&eacute;&#233;&#xe9;&amp;lt;",
            &[("mode", "Decode")]
        ),
        "<ééé&lt;"
    );
    let z = txt("gzip", "hello hello", &[]);
    assert!(z.starts_with("H4sI"));
    assert_eq!(txt("gzip", &z, &[("mode", "Decompress")]), "hello hello");
}

#[test]
fn hashes_match_published_values() {
    let o = go("hash", "abc", &[]).unwrap();
    assert_eq!(row(&o, "MD5"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(row(&o, "SHA-1"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        row(&o, "SHA-256"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(row(&o, "SHA-384").starts_with("cb00753f45a35e8bb5a03d699ac65007"));
    assert!(row(&o, "SHA-512").starts_with("ddaf35a193617abacc417349ae204131"));
    // RFC 4231, test case 2
    let o = go("hash", "what do ya want for nothing?", &[("key", "Jefe")]).unwrap();
    assert_eq!(
        row(&o, "HMAC SHA-256"),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    assert!(
        go(
            "hash",
            "abc",
            &[(
                "expected",
                "BA7816BF 8F01CFEA 414140DE 5DAE2223 B00361A3 96177A9C B410FF61 F20015AD"
            )]
        )
        .unwrap()
        .note
        .contains("SHA-256")
    );
    assert!(
        go("hash", "abc", &[("expected", "00")])
            .unwrap()
            .note
            .contains("not match")
    );
}

#[test]
fn large_files_hash_like_system_tools() {
    let data: Vec<u8> = (0..3_000_001u32).map(|n| (n * 31 % 251) as u8).collect();
    let p = file("big2", &data);
    let o = with_file("hash", "big", &data, &[]).unwrap();
    for (cmd, name) in [
        ("md5sum", "MD5"),
        ("sha1sum", "SHA-1"),
        ("sha256sum", "SHA-256"),
        ("sha384sum", "SHA-384"),
        ("sha512sum", "SHA-512"),
    ] {
        let s = std::process::Command::new(cmd)
            .arg(&p)
            .output()
            .unwrap()
            .stdout;
        assert_eq!(
            String::from_utf8(s)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap(),
            row(&o, name)
        );
    }
    std::fs::remove_file(p).unwrap();
}

#[test]
fn jwt_from_the_specification() {
    // RFC 7515, appendix A.1
    let t = "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let k =
        "AyM1SysPpbyDfgZld3umj1qzKObwVMkoqQ-EstJQLr_T-1qS0gZH75aKtMN3Yj0iPS4hcgUuTwjAzZr1Z9CAow";
    let o = go("jwt", t, &[("secret", k), ("secret-base64", "true")]).unwrap();
    assert_eq!(row(&o, "Signature"), "Valid");
    assert!(row(&o, "Expires").contains("2011-03-22") && row(&o, "Expires").contains("expired"));
    assert!(o.text.contains("\"iss\": \"joe\""));
    assert_eq!(
        row(&go("jwt", t, &[("secret", "wrong")]).unwrap(), "Signature"),
        "Does not match"
    );
    assert!(row(&go("jwt", t, &[]).unwrap(), "Signature").starts_with("Not checked"));
    for a in ["HS256", "HS384", "HS512"] {
        let s = txt(
            "jwt",
            r#"{"sub":"1"}"#,
            &[("mode", "Sign"), ("algorithm", a), ("secret", "s")],
        );
        assert_eq!(
            row(&go("jwt", &s, &[("secret", "s")]).unwrap(), "Signature"),
            "Valid"
        );
    }
}

#[test]
fn certificates() {
    let pem = include_str!("data/cert.pem");
    let o = go("certificate", pem, &[]).unwrap();
    assert!(row(&o, "Subject").contains("CN=test.example"));
    assert_eq!(row(&o, "Alternative names"), "test.example, 10.0.0.1");
    assert_eq!(
        row(&o, "SHA-256 fingerprint"),
        include_str!("data/cert.sha256").trim()
    );
    assert!(
        row(&o, "Public key").contains("256 bits"),
        "{}",
        row(&o, "Public key")
    );
    assert_eq!(
        go("certificate", &format!("{pem}{pem}"), &[]).unwrap().note,
        "2 certificates"
    );
    assert!(go("certificate", "hello", &[]).is_err());
}

#[test]
fn qr_and_images_round_trip() {
    for s in ["https://example.com/?q=é", &"long ".repeat(100)] {
        let png = go("qr", s, &[]).unwrap().image.unwrap();
        assert_eq!(with_file("qr", "qr.png", &png, &[]).unwrap().text, s);
        let uri = with_file("base64-image", "im.png", &png, &[]).unwrap().text;
        assert!(uri.starts_with("data:image/png;base64,"));
        assert_eq!(go("base64-image", &uri, &[]).unwrap().bytes.unwrap(), png);
    }
    assert!(go("qr", &"x".repeat(5000), &[]).is_err());
}

#[test]
fn xml_layout() {
    let s = "<?xml version=\"1.0\"?><!--c--><a x=\"1>2\"><b/><c>t</c><p>one <i>two</i> three</p><d><![CDATA[<z>]]></d><e> </e></a>";
    let o = txt("xml", s, &[]);
    assert_eq!(
        o,
        "<?xml version=\"1.0\"?>\n<!--c-->\n<a x=\"1>2\">\n  <b/>\n  <c>t</c>\n  <p>one <i>two</i> three</p>\n  <d><![CDATA[<z>]]></d>\n  <e> </e>\n</a>"
    );
    assert_eq!(txt("xml", &o, &[("indent", "Minified")]), s);
    assert!(
        txt("xml", "<!DOCTYPE a [<!ELEMENT a (#PCDATA)>]><a>x</a>", &[]).contains("]>\n<a>x</a>")
    );
    for t in ["xml", "xml-check"] {
        assert!(go(t, "<a><b></a>", &[]).unwrap_err().contains("1:"));
    }
    // Entities that expand without end must be refused, not followed.
    let bomb = "<!DOCTYPE l [<!ENTITY a \"&b;&b;\"><!ENTITY b \"&a;&a;\">]><l>&a;</l>";
    assert!(go("xml-check", bomb, &[]).is_err());
}

#[test]
fn sql_layout() {
    let o = txt(
        "sql",
        "select a, b from t where x = 'select' and y in (1,2)",
        &[],
    );
    assert!(
        o.starts_with("SELECT\n  a,\n  b\nFROM\n  t\nWHERE") && o.contains("'select'"),
        "{o}"
    );
}

#[test]
fn generators() {
    for (v, n) in [
        ("4 (random)", '4'),
        ("7 (time-ordered)", '7'),
        ("1 (time-based)", '1'),
    ] {
        let o = txt("uuid", "", &[("version", v), ("count", "200")]);
        let l: std::collections::HashSet<_> = o.lines().collect();
        assert_eq!(l.len(), 200);
        assert!(
            l.iter()
                .all(|u| u.len() == 36 && u.chars().nth(14) == Some(n))
        );
    }
    let o = txt(
        "password",
        "",
        &[("length", "8"), ("count", "300"), ("clear", "true")],
    );
    for p in o.lines() {
        assert_eq!(p.len(), 8);
        assert!(
            p.contains(|c: char| c.is_ascii_digit())
                && p.contains(|c: char| c.is_ascii_lowercase())
                && p.contains(|c: char| c.is_ascii_uppercase())
                && p.contains(|c: char| c.is_ascii_punctuation())
        );
        assert!(!p.contains(['I', 'l', '1', 'O', '0', 'o']));
    }
    assert!(
        go(
            "password",
            "",
            &[
                ("lower", "false"),
                ("upper", "false"),
                ("digits", "false"),
                ("symbols", "false")
            ]
        )
        .is_err()
    );
}

#[test]
fn regexes() {
    let o = go("regex", "é a1 b22", &[("pattern", r"(?<l>[a-z])(\d+)")]).unwrap();
    assert_eq!(o.note, "2 matches");
    assert_eq!(o.marks, [(3, 5), (6, 9)]);
    assert!(
        o.text.contains("l = \"b\"") && o.text.contains("$2 = \"22\""),
        "{}",
        o.text
    );
    assert_eq!(
        txt(
            "regex",
            "a1 b2",
            &[("pattern", r"(\w)(\d)"), ("replace", "$2$1")]
        ),
        "1a 2b"
    );
    assert_eq!(
        go("regex", "foobar foobaz", &[("pattern", "foo(?=baz)")])
            .unwrap()
            .marks,
        [(7, 10)]
    );
    assert!(go("regex", "x", &[("pattern", "(")]).is_err());
    let t = std::time::Instant::now();
    let _ = go("regex", &"a".repeat(40), &[("pattern", r"(a+)+\1b(?=c)")]);
    assert!(t.elapsed().as_secs() < 10);
}

#[test]
fn text_tools() {
    for (a, w) in [
        ("camelCase", "parseHttpUrl2"),
        ("PascalCase", "ParseHttpUrl2"),
        ("snake_case", "parse_http_url2"),
        ("CONSTANT_CASE", "PARSE_HTTP_URL2"),
        ("kebab-case", "parse-http-url2"),
        ("Title Case", "Parse Http Url2"),
    ] {
        for s in ["parseHTTPUrl2", "parse http-url2"] {
            assert_eq!(txt("text", s, &[("action", a)]), w);
        }
    }
    assert_eq!(
        txt("text", "b\na\nb", &[("action", "Remove duplicate lines")]),
        "b\na"
    );
    let e = "a\"\\\n\té/";
    assert_eq!(txt("escape", e, &[]), r#"a\"\\\n\té/"#);
    assert_eq!(
        txt(
            "escape",
            r#"a\"\\\n\t\u00e9/\ud83d\ude00\x41"#,
            &[("mode", "Unescape")]
        ),
        "a\"\\\n\té/😀A"
    );
    for f in ["Shell", "Regex"] {
        let s = txt("escape", "it's $5.00 (a+b)", &[("for", f)]);
        assert_eq!(
            txt("escape", &s, &[("for", f), ("mode", "Unescape")]),
            "it's $5.00 (a+b)"
        );
    }
    assert_eq!(
        go(
            "jsonpath",
            r#"{"i":[{"p":5,"n":"a"},{"p":20,"n":"b"}]}"#,
            &[("path", "$.i[?@.p < 10].n")]
        )
        .unwrap()
        .text,
        "[\n  \"a\"\n]"
    );
    let d = two("diff", "a\nb\nc", "a\nx\nc\n", &[]);
    assert_eq!(d.note, "1 added, 1 removed");
    assert!(d.text.contains("\n-b\n+x\n"), "{}", d.text);
    assert_eq!(two("diff", "a", "a\n", &[]).note, "No differences");
    for (s, w) in [
        ("In both", "b"),
        ("Only in A", "a"),
        ("Only in B", "C"),
        ("In either", "a\nb\nC"),
    ] {
        assert_eq!(
            two(
                "list-compare",
                "a\nb\nb",
                "B\nC",
                &[("show", s), ("ignore-case", "true")]
            )
            .text,
            w
        );
    }
}

#[test]
fn markdown_blocks() {
    let s = "# T <x>\n\npara **b** `c` [l](http://u)\n\n- one\n  - two\n- [x] done\n\n> q\n\n```rust\nfn a<T>() {}\n```\n\n| a | b |\n|---|---|\n| 1 | *2* |\n\n---\n\n1. x\n2. y\n\n![alt](http://img) <script>";
    let b = go("markdown", s, &[]).unwrap().blocks;
    let para = |q, d, m: &str, t: &str| Block::Para {
        quote: q,
        depth: d,
        marker: m.into(),
        markup: t.into(),
    };
    assert_eq!(
        b,
        vec![
            Block::Heading(1, "T &lt;x&gt;".into()),
            para(
                0,
                0,
                "",
                "para <b>b</b> <tt>c</tt> <u>l</u> <small>(http://u)</small>"
            ),
            para(0, 1, "•", "one"),
            para(0, 2, "•", "two"),
            para(0, 1, "☑", "done"),
            para(1, 0, "", "q"),
            Block::Code("fn a<T>() {}".into(), "rust".into()),
            Block::Table(vec![
                vec!["a".into(), "b".into()],
                vec!["1".into(), "<i>2</i>".into()]
            ]),
            Block::Rule,
            para(0, 1, "1.", "x"),
            para(0, 1, "2.", "y"),
            para(
                0,
                0,
                "",
                "<i>[Image: alt]</i> <small>(http://img)</small> &lt;script&gt;"
            ),
        ]
    );
    assert!(txt("markdown", "# a", &[("view", "HTML source")]).contains("<h1>a</h1>"));
}

#[test]
fn detection() {
    for (s, w) in [
        ("{\"a\":1}", Some("json")),
        ("<a/>", Some("xml")),
        ("1700000000", Some("timestamp")),
        ("*/5 * * * *", Some("cron")),
        ("a%20b%26c", Some("url")),
        ("select * from t", Some("sql")),
        ("SELECT a\nFROM t", Some("sql")),
        ("with x as (select 1) select * from x", Some("sql")),
        ("aGVsbG8gd29ybGQgMTIz", Some("base64")),
        ("0xff", Some("number-base")),
        ("hello world", None),
        ("internationalization", None),
        ("9812345678901", Some("timestamp")),
        ("Selected items from the list", None),
        ("", None),
        ("With love from Nepal", None),
    ] {
        assert_eq!(detect(s), w, "{s}");
    }
    assert_eq!(detect(include_str!("data/cert.pem")), Some("certificate"));
}

#[test]
fn command_line_options() {
    let t = tools::find("json").unwrap();
    let a = |s: &str| cli::parse(t, &s.split(' ').map(String::from).collect::<Vec<_>>());
    let (i, f) = a("--indent 4 --sort x.json").unwrap();
    assert_eq!(
        (i.get("indent"), i.on("sort"), f),
        ("4 spaces", true, vec!["x.json".to_string()])
    );
    for bad in ["--nope", "--indent", "--indent five", "a b"] {
        assert!(a(bad).is_err(), "{bad}");
    }
}

#[test]
fn nepali_calendar_matches_history() {
    use santool::tools::everyday::{ad_to_bs, bs_to_ad};
    let d = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
    // Well-known events, recorded in both calendars, and new year days.
    for (bs, ad) in [
        ((2007, 11, 7), d(1951, 2, 18)),
        ((2017, 9, 1), d(1960, 12, 15)),
        ((2046, 12, 26), d(1990, 4, 8)),
        ((2058, 2, 19), d(2001, 6, 1)),
        ((2063, 1, 11), d(2006, 4, 24)),
        ((2065, 2, 15), d(2008, 5, 28)),
        ((2072, 1, 12), d(2015, 4, 25)),
        ((2072, 6, 3), d(2015, 9, 20)),
        ((2077, 1, 1), d(2020, 4, 13)),
        ((2080, 1, 1), d(2023, 4, 14)),
        ((2081, 1, 1), d(2024, 4, 13)),
        ((2082, 1, 1), d(2025, 4, 14)),
        ((2083, 1, 1), d(2026, 4, 14)),
    ] {
        assert_eq!(bs_to_ad(bs), Some(ad), "{bs:?}");
        assert_eq!(ad_to_bs(ad), Some(bs));
    }
    // Every supported day, in order, without gaps; and every new year in mid-April.
    let (mut day, mut n) = (d(1943, 4, 14), 0);
    while let Some(bs) = ad_to_bs(day) {
        assert_eq!(bs_to_ad(bs), Some(day));
        if (bs.1, bs.2) == (1, 1) {
            assert!(
                (13..=15).contains(&chrono::Datelike::day(&day)),
                "{bs:?} {day}"
            );
            n += 1;
        }
        day = day.succ_opt().unwrap();
    }
    assert_eq!(n, 91);
    let o = go("nepali-date", "२०७२/१/१२", &[("from", "Nepali (BS)")]).unwrap();
    assert_eq!(row(&o, "English date in words"), "Saturday, 25 April 2015");
    assert_eq!(row(&o, "नेपाली मिति"), "२०७२ बैशाख १२, शनिबार");
    assert!(go("nepali-date", "2083-01-33", &[("from", "Nepali (BS)")]).is_err());
    assert!(
        go("nepali-date", "2083-01-01", &[])
            .unwrap_err()
            .contains("supported")
    );
    assert_eq!(
        row(&go("nepali-date", "", &[]).unwrap(), "From today"),
        "today"
    );
}

#[test]
fn land_units_and_calculator() {
    let o = go("land-area", "1", &[]).unwrap();
    assert_eq!(
        (
            row(&o, "Square feet"),
            row(&o, "Aana"),
            row(&o, "Square metres")
        ),
        ("5476".into(), "16".into(), "508.737".into())
    );
    assert_eq!(
        row(
            &go("land-area", "1-0-0", &[("from", "Bigha-Kattha-Dhur")]).unwrap(),
            "Square feet"
        ),
        "72900"
    );
    for s in ["5-3-2-1", "0-15-3-3", "12-0-0-0.5"] {
        assert_eq!(
            row(&go("land-area", s, &[]).unwrap(), "Ropani-Aana-Paisa-Daam"),
            s
        );
    }
    assert_eq!(
        row(
            &go("land-area", "2-19-19.75", &[("from", "Bigha-Kattha-Dhur")]).unwrap(),
            "Bigha-Kattha-Dhur"
        ),
        "2-19-19.75"
    );
    assert_eq!(
        row(
            &go("land-area", "508.737", &[("from", "Square metres")]).unwrap(),
            "Ropani-Aana-Paisa-Daam"
        ),
        "1-0-0-0"
    );
    assert!(go("land-area", "1-2-3-4-5", &[]).is_err() && go("land-area", "-5", &[]).is_err());
    let u = |s: &str, r: &str| row(&go("units", s, &[]).unwrap(), r);
    assert_eq!(
        (
            u("10 km", "Miles"),
            u("212 f", "Celsius"),
            u("1 tola", "Grams"),
            u("5 min", "Seconds")
        ),
        (
            "6.213712".into(),
            "100".into(),
            "11.6638".into(),
            "300".into()
        )
    );
    assert_eq!(
        (
            u("1 GiB to mb", "Mebibytes (1024²)"),
            u("1 bigha", "Kattha"),
            u("-40°C", "Fahrenheit"),
            u("2*3 ft", "Inches")
        ),
        ("1024".into(), "20".into(), "-40".into(), "72".into())
    );
    assert!(go("units", "10", &[]).is_err() && go("units", "5 xyz", &[]).is_err());
    let o = go("calculator", "15% of 2400\nsqrt(16)+1,000\n\n7", &[]).unwrap();
    assert_eq!(
        (o.text.as_str(), o.note.as_str()),
        ("360\n1004\n\n7", "Total: 1371")
    );
    assert_eq!(txt("calculator", "hello", &[]), "?");
}
