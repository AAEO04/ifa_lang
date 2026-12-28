//! # Odù Domain Transpilation
//!
//! Transpiles Odù domain calls (Irosu.fo, Odi.ka, etc.) to Rust code.

use super::constants::matches_method;
use super::constants::{
    ika, irosu, iwori, obara, odi, ofun, ogbe, ogunda, okanran, osa, ose, otura, oturupon, owonrin,
    oyeku,
};
use super::core::RustTranspiler;
use ifa_types::ast::OduCall;

impl RustTranspiler {
    /// Transpile an Odù domain call to Rust
    pub fn transpile_odu_call(&mut self, call: &OduCall) -> String {
        let args: Vec<String> = call
            .args
            .iter()
            .map(|a| self.transpile_expression(a))
            .collect();
        let domain_str = format!("{:?}", call.domain).to_lowercase();
        let method = call.method.to_lowercase();

        match domain_str.as_str() {
            // ═══════════════════════════════════════════════════════════════════
            // ỌGBÈ (1111) - System, CLI Args, Lifecycle
            // ═══════════════════════════════════════════════════════════════════
            "ogbe" if matches_method(&method, ogbe::ARGS) => {
                "IfaValue::List(std::env::args().skip(1).map(|s| IfaValue::Str(s)).collect())".to_string()
            }
            "ogbe" if matches_method(&method, ogbe::ENV) => {
                if let Some(key) = args.first() {
                    format!("match std::env::var(if let IfaValue::Str(s) = {} {{ s }} else {{ String::new() }}) {{ Ok(v) => IfaValue::Str(v), Err(_) => IfaValue::Nil }}", key)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ogbe" if matches_method(&method, ogbe::EXIT) => {
                if let Some(arg) = args.first() {
                    format!("std::process::exit(match {} {{ IfaValue::Int(n) => n as i32, _ => 0 }})", arg)
                } else {
                    "std::process::exit(0)".to_string()
                }
            }
            "ogbe" if matches_method(&method, ogbe::CWD) => {
                "IfaValue::Str(std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default())".to_string()
            }

            // ═══════════════════════════════════════════════════════════════════
            // ỌYÈKÚ (0000) - Exit/Sleep
            // ═══════════════════════════════════════════════════════════════════
            "oyeku" if matches_method(&method, oyeku::EXIT) => {
                if let Some(arg) = args.first() {
                    format!("std::process::exit(match {} {{ IfaValue::Int(n) => n as i32, _ => 0 }})", arg)
                } else {
                    "std::process::exit(0)".to_string()
                }
            }
            "oyeku" if matches_method(&method, oyeku::SLEEP) => {
                if let Some(arg) = args.first() {
                    format!("std::thread::sleep(std::time::Duration::from_millis(match {} {{ IfaValue::Int(n) => n as u64, _ => 1000 }}))", arg)
                } else {
                    "std::thread::sleep(std::time::Duration::from_secs(1))".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÌWÒRÌ (0110) - Time, Iteration
            // ═══════════════════════════════════════════════════════════════════
            "iwori" if matches_method(&method, iwori::NOW) => {
                "IfaValue::Int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0))".to_string()
            }
            "iwori" if matches_method(&method, iwori::NOW_MS) => {
                "IfaValue::Int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0))".to_string()
            }
            "iwori" if matches_method(&method, iwori::ITERATE) => {
                if args.len() >= 2 {
                    format!("IfaValue::List((match {} {{ IfaValue::Int(s) => s, _ => 0 }}..match {} {{ IfaValue::Int(e) => e, _ => 0 }}).map(|i| IfaValue::Int(i)).collect())", args[0], args[1])
                } else {
                    "IfaValue::List(vec![])".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÒDÍ (1001) - Files
            // ═══════════════════════════════════════════════════════════════════
            "odi" if matches_method(&method, odi::READ) => {
                if let Some(path) = args.first() {
                    format!("match std::fs::read_to_string(if let IfaValue::Str(s) = {} {{ s }} else {{ String::new() }}) {{ Ok(c) => IfaValue::Str(c), Err(e) => {{ let mut m = HashMap::new(); m.insert(\"kind\".to_string(), IfaValue::Str(\"IoError\".to_string())); m.insert(\"message\".to_string(), IfaValue::Str(e.to_string())); IfaValue::Map(m) }} }}", path)
                } else {
                    "{ let mut m = HashMap::new(); m.insert(\"kind\".to_string(), IfaValue::Str(\"TypeError\".to_string())); m.insert(\"message\".to_string(), IfaValue::Str(\"odi.read expects a path\".to_string())); IfaValue::Map(m) }".to_string()
                }
            }
            "odi" if matches_method(&method, odi::WRITE) => {
                if args.len() >= 2 {
                    format!("match ({}, {}) {{ (IfaValue::Str(p), IfaValue::Str(c)) => match std::fs::write(&p, &c) {{ Ok(()) => IfaValue::Bool(true), Err(e) => {{ let mut m = HashMap::new(); m.insert(\"kind\".to_string(), IfaValue::Str(\"IoError\".to_string())); m.insert(\"message\".to_string(), IfaValue::Str(e.to_string())); IfaValue::Map(m) }} }}, _ => {{ let mut m = HashMap::new(); m.insert(\"kind\".to_string(), IfaValue::Str(\"TypeError\".to_string())); m.insert(\"message\".to_string(), IfaValue::Str(\"odi.write expects (path, content) strings\".to_string())); IfaValue::Map(m) }} }}", args[0], args[1])
                } else {
                    "{ let mut m = HashMap::new(); m.insert(\"kind\".to_string(), IfaValue::Str(\"TypeError\".to_string())); m.insert(\"message\".to_string(), IfaValue::Str(\"odi.write expects path and content\".to_string())); IfaValue::Map(m) }".to_string()
                }
            }
            "odi" if matches_method(&method, odi::EXISTS) => {
                if let Some(path) = args.first() {
                    format!("IfaValue::Bool(if let IfaValue::Str(p) = {} {{ std::path::Path::new(&p).exists() }} else {{ false }})", path)
                } else {
                    "IfaValue::Bool(false)".to_string()
                }
            }
            "odi" if matches_method(&method, odi::DELETE) => {
                if let Some(path) = args.first() {
                    format!("IfaValue::Bool(if let IfaValue::Str(p) = {} {{ std::fs::remove_file(&p).is_ok() }} else {{ false }})", path)
                } else {
                    "IfaValue::Bool(false)".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÌROSÙ - Console I/O
            // ═══════════════════════════════════════════════════════════════════
            "irosu" if matches_method(&method, irosu::PRINT) || matches_method(&method, irosu::PRINTLN) => {
                format!("println!(\"{{}}\", {})", args.join(", "))
            }
            "irosu" if matches!(method.as_str(), "fo_asise" | "stderr" | "eprintln") => {
                format!("eprintln!(\"{{}}\", {})", args.join(", "))
            }
            "irosu" if matches_method(&method, irosu::READ) => {
                "{ let mut s = String::new(); std::io::stdin().read_line(&mut s).ok(); IfaValue::Str(s.trim().to_string()) }".to_string()
            }

            // ═══════════════════════════════════════════════════════════════════
            // ỌWỌNRÍN - Random
            // ═══════════════════════════════════════════════════════════════════
            "owonrin" if matches_method(&method, owonrin::RANDOM) => {
                self.needs_rand = true;
                "IfaValue::Float(rand::random::<f64>())".to_string()
            }
            "owonrin" if matches_method(&method, owonrin::RANGE) => {
                self.needs_rand = true;
                if args.len() >= 2 {
                    format!("IfaValue::Int(rand::Rng::gen_range(&mut rand::thread_rng(), match {} {{ IfaValue::Int(n) => n, _ => 0 }}..match {} {{ IfaValue::Int(n) => n, _ => 100 }}))", args[0], args[1])
                } else {
                    "IfaValue::Int(rand::Rng::gen_range(&mut rand::thread_rng(), 0..100))".to_string()
                }
            }
            "owonrin" if matches_method(&method, owonrin::BOOL) => {
                self.needs_rand = true;
                "IfaValue::Bool(rand::random::<bool>())".to_string()
            }

            // ═══════════════════════════════════════════════════════════════════
            // ỌKÀNRÀN - Errors, Assertions
            // ═══════════════════════════════════════════════════════════════════
            "okanran" if matches_method(&method, okanran::ASSERT) => {
                if let Some(cond) = args.first() {
                    let msg = args.get(1).cloned().unwrap_or_else(|| "\"Assertion failed\"".to_string());
                    format!("if !({}).is_truthy() {{ std::panic::panic_any(IfaValue::Str({}.to_string())); }}", cond, msg)
                } else {
                    "std::panic::panic_any(IfaValue::Str(\"Ọ̀kànràn.assert requires a condition\".to_string()))".to_string()
                }
            }
            "okanran" if matches_method(&method, okanran::EQUALS) => {
                if args.len() >= 2 {
                    format!("if {} != {} {{ std::panic::panic_any(IfaValue::Str(format!(\"Assertion failed: {{:?}} != {{:?}}\", {}, {}))); }}", args[0], args[1], args[0], args[1])
                } else {
                    "std::panic::panic_any(IfaValue::Str(\"Ọ̀kànràn.equals requires 2 arguments\".to_string()))".to_string()
                }
            }
            "okanran" if matches_method(&method, okanran::DIE) => {
                if let Some(msg) = args.first() {
                    format!("std::panic::panic_any(IfaValue::Str({}.to_string()))", msg)
                } else {
                    "std::panic::panic_any(IfaValue::Str(\"Fatal error\".to_string()))".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÒGÚNDÁ (1110) - Arrays/Lists
            // ═══════════════════════════════════════════════════════════════════
            "ogunda" if method == "da" || method == "create" || method == "new" => {
                format!("IfaValue::List(std::sync::Arc::new(vec![{}]))", args.join(", "))
            }
            "ogunda" if matches_method(&method, ogunda::LENGTH) || method == "iwon" => {
                if let Some(list) = args.first() {
                    format!("IfaValue::Int(match {} {{ IfaValue::List(l) => l.len() as i64, _ => 0 }})", list)
                } else {
                    "IfaValue::Int(0)".to_string()
                }
            }
            "ogunda" if matches_method(&method, ogunda::APPEND) || method == "fi" => {
                if args.len() >= 2 {
                    format!("IfaValue::list({{ let mut l = match {} {{ IfaValue::List(inner) => inner.as_ref().clone(), _ => vec![] }}; l.push({}.clone()); l }})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ogunda" if method == "pop" || method == "mu" || method == "yọ" => {
                if let Some(list) = args.first() {
                    format!("match {} {{ IfaValue::List(inner) => inner.last().cloned().unwrap_or(IfaValue::Nil), _ => IfaValue::Nil }}", list)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ogunda" if method == "map" || method == "yi_pada" || method == "yipada" || method == "maapu" => {
                if args.len() >= 2 {
                    format!("IfaValue::list({{ let l = match {} {{ IfaValue::List(inner) => inner.as_ref().clone(), _ => vec![] }}; let f = {}; l.into_iter().map(f).collect() }})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ogunda" if method == "filter" || method == "yan" || method == "sajo" || method == "ṣàjọ" => {
                if args.len() >= 2 {
                    format!("IfaValue::list({{ let l = match {} {{ IfaValue::List(inner) => inner.as_ref().clone(), _ => vec![] }}; let f = {}; l.into_iter().filter(|x| f(x.clone()).is_truthy()).collect() }})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ogunda" if method == "reduce" || method == "seku" || method == "ṣẹ́kù" || method == "fold" || method == "din" => {
                if args.len() == 2 {
                    format!("{{ let l = match {} {{ IfaValue::List(inner) => inner.as_ref().clone(), _ => vec![] }}; let f = {}; if l.is_empty() {{ IfaValue::Nil }} else {{ let mut acc = l[0].clone(); for item in l.into_iter().skip(1) {{ acc = f(acc, item); }} acc }} }}", args[0], args[1])
                } else if args.len() >= 3 {
                    format!("{{ let l = match {} {{ IfaValue::List(inner) => inner.as_ref().clone(), _ => vec![] }}; let f = {}; let mut acc = {}; for item in l {{ acc = f(acc, item); }} acc }}", args[0], args[2], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ỌSÁ - Async
            // ═══════════════════════════════════════════════════════════════════
            "osa" if matches_method(&method, osa::SPAWN) => {
                self.has_async = true;
                self.needs_tokio = true;
                if let Some(expr) = args.first() {
                    format!("tokio::spawn(async move {{ {} }})", expr)
                } else {
                    "tokio::spawn(async {})".to_string()
                }
            }
            "osa" if matches_method(&method, osa::SLEEP) => {
                self.has_async = true;
                self.needs_tokio = true;
                if let Some(arg) = args.first() {
                    format!("tokio::time::sleep(tokio::time::Duration::from_millis(match {} {{ IfaValue::Int(n) => n as u64, _ => 1000 }})).await", arg)
                } else {
                    "tokio::time::sleep(tokio::time::Duration::from_secs(1)).await".to_string()
                }
            }
            "osa" if matches_method(&method, osa::AWAIT) => {
                self.has_async = true;
                if let Some(arg) = args.first() {
                    format!("{}.await", arg)
                } else {
                    "/* await requires expression */".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÒTÚRÁ - Networking
            // ═══════════════════════════════════════════════════════════════════
            "otura" if matches_method(&method, otura::GET) => {
                self.has_async = true;
                self.needs_reqwest = true;
                self.needs_tokio = true;
                if let Some(url) = args.first() {
                    format!("match reqwest::get(if let IfaValue::Str(s) = {} {{ s }} else {{ String::new() }}).await {{ Ok(r) => IfaValue::Str(r.text().await.unwrap_or_default()), Err(_) => IfaValue::Nil }}", url)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "otura" if matches_method(&method, otura::POST) => {
                self.has_async = true;
                self.needs_reqwest = true;
                self.needs_tokio = true;
                if args.len() >= 2 {
                    format!("match reqwest::Client::new().post(if let IfaValue::Str(s) = {} {{ s }} else {{ String::new() }}).body(if let IfaValue::Str(s) = {} {{ s }} else {{ String::new() }}).send().await {{ Ok(r) => IfaValue::Str(r.text().await.unwrap_or_default()), Err(_) => IfaValue::Nil }}", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÌRẸTẸ̀ - Crypto (routed through StdRegistry fallback bridge for real ring/SHA-256/PBKDF2 parity)
            // ═══════════════════════════════════════════════════════════════════

            // ═══════════════════════════════════════════════════════════════════
            // ỌṢẸ́ - Debug
            // ═══════════════════════════════════════════════════════════════════
            "ose" if matches_method(&method, ose::DEBUG) => {
                if let Some(arg) = args.first() {
                    format!("{{ eprintln!(\"[Ọ̀ṣẹ́ DEBUG] {{:?}}\", {}); {} }}", arg, arg)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÒFÚN - Reflection
            // ═══════════════════════════════════════════════════════════════════
            "ofun" if matches_method(&method, ofun::IS_ALIVE) => {
                "IfaValue::Bool(true)".to_string()
            }
            "ofun" if matches_method(&method, ofun::TYPE_OF) => {
                if let Some(arg) = args.first() {
                    format!("IfaValue::Str(match {} {{ IfaValue::Int(_) => \"Int\", IfaValue::Float(_) => \"Float\", IfaValue::Str(_) => \"Str\", IfaValue::Bool(_) => \"Bool\", IfaValue::List(_) => \"List\", IfaValue::Map(_) => \"Map\", IfaValue::Ptr {{ .. }} => \"Ptr\", IfaValue::Resource(_) => \"Resource\", IfaValue::Ire(_) | IfaValue::Ibi(_) => \"Result\", IfaValue::Nil => \"Nil\", }}.to_string())", arg)
                } else {
                    "IfaValue::Str(\"Nil\".to_string())".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ỌBÀRÀ - Math
            // ═══════════════════════════════════════════════════════════════════
            "obara" if matches_method(&method, obara::ADD) => {
                if args.len() >= 2 {
                    format!("({} + {})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "obara" if matches_method(&method, obara::ADD_DECIMAL) => {
                if args.len() >= 3 {
                    format!("ifa_std::odu::obara::Obara.fikun_odidi(({}).as_int(), ({}).as_int(), ({}).as_int() as u32).map(IfaValue::Int).unwrap_or(IfaValue::Nil)", args[0], args[1], args[2])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "obara" if matches_method(&method, obara::ADD_DECIMAL_ROUNDED) => {
                if args.len() >= 4 {
                    format!("ifa_std::odu::obara::Obara.fikun_rounded(({}).as_int(), ({}).as_int(), ({}).as_int() as u32, {}).map(IfaValue::Int).unwrap_or(IfaValue::Nil)", args[0], args[1], args[2], args[3])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "obara" if matches_method(&method, obara::MUL) => {
                if args.len() >= 2 {
                    format!("({} * {})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "obara" if matches_method(&method, obara::MUL_DECIMAL) => {
                if args.len() >= 3 {
                    format!("ifa_std::odu::obara::Obara.isodipupo_odidi(({}).as_int(), ({}).as_int(), ({}).as_int() as u32).map(IfaValue::Int).unwrap_or(IfaValue::Nil)", args[0], args[1], args[2])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "obara" if matches_method(&method, obara::POW) => {
                if args.len() >= 2 {
                    format!("{}.pow(&{})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "obara" if matches_method(&method, obara::SQRT) => {
                if let Some(arg) = args.first() {
                    format!("match {} {{ IfaValue::Int(n) => IfaValue::Float((n as f64).sqrt()), IfaValue::Float(f) => IfaValue::Float(f.sqrt()), _ => IfaValue::Nil }}", arg)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÒTÚRÚPỌ̀N - Math
            // ═══════════════════════════════════════════════════════════════════
            "oturupon" if matches_method(&method, oturupon::SUB) => {
                if args.len() >= 2 {
                    format!("({} - {})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "oturupon" if matches_method(&method, oturupon::SUB_DECIMAL) => {
                if args.len() >= 3 {
                    format!("ifa_std::odu::oturupon::Oturupon.din_odidi(({}).as_int(), ({}).as_int(), ({}).as_int() as u32).map(IfaValue::Int).unwrap_or(IfaValue::Nil)", args[0], args[1], args[2])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "oturupon" if matches_method(&method, oturupon::DIV) => {
                if args.len() >= 2 {
                    format!("({} / {})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "oturupon" if matches_method(&method, oturupon::DIV_DECIMAL_SCALED) => {
                if args.len() >= 4 {
                    format!("ifa_std::odu::oturupon::Oturupon.pin_odidi_scaled(({}).as_int(), ({}).as_int(), ({}).as_int() as u32, {}).map(IfaValue::Int).unwrap_or(IfaValue::Nil)", args[0], args[1], args[2], args[3])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }

            // ═══════════════════════════════════════════════════════════════════
            // ÌKÁ - Strings
            // ═══════════════════════════════════════════════════════════════════
            "ika" if matches_method(&method, ika::LEN) => {
                if let Some(arg) = args.first() {
                    format!("match {} {{ IfaValue::Str(s) => IfaValue::Int(s.len() as i64), IfaValue::List(l) => IfaValue::Int(l.len() as i64), _ => IfaValue::Nil }}", arg)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ika" if matches_method(&method, ika::SLICE) => {
                if args.len() >= 3 {
                    format!("match ({}, {}, {}) {{ (IfaValue::Str(s), IfaValue::Int(start), IfaValue::Int(end)) => IfaValue::Str(s[start as usize..end as usize].to_string()), (IfaValue::List(l), IfaValue::Int(start), IfaValue::Int(end)) => IfaValue::List(l[start as usize..end as usize].to_vec()), _ => IfaValue::Nil }}", args[0], args[1], args[2])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ika" if matches_method(&method, ika::CONCAT) => {
                if args.len() >= 2 {
                    format!("({} + {})", args[0], args[1])
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ika" if matches_method(&method, ika::HTML_TITLE) => {
                if let Some(arg) = args.first() {
                    format!("match {} {{ IfaValue::Str(s) => IfaValue::Str(s.split(\"<title>\").nth(1).unwrap_or(\"\").split(\"</title>\").next().unwrap_or(\"\").to_string()), _ => IfaValue::Nil }}", arg)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }
            "ika" if matches_method(&method, ika::STRIP_HTML) => {
                if let Some(arg) = args.first() {
                    format!("match {} {{ IfaValue::Str(s) => {{ let mut res = String::new(); let mut in_tag = false; for c in s.chars() {{ if c == '<' {{ in_tag = true; }} else if c == '>' {{ in_tag = false; }} else if !in_tag {{ res.push(c); }} }} IfaValue::Str(res) }}, _ => IfaValue::Nil }}", arg)
                } else {
                    "IfaValue::Nil".to_string()
                }
            }

            "coop" => {
                format!(
                    "compile_error!(\"ifa-transpiler: Coop.{} is VM-only (use `ifa run` instead of `ifa build`)\")",
                    method
                )
            }

            // ═══════════════════════════════════════════════════════════════════
            // Registered Odù / hardware method fallback → shared ifa-std StdRegistry bridge.
            // Unregistered / VM-coroutine-only methods emit compile_error!.
            // ═══════════════════════════════════════════════════════════════════
            _ => {
                if let Some(domain_id) = call.domain.dispatch_id()
                    && is_bridged_odu_method(call.domain, &method)
                {
                    self.needs_std_bridge = true;
                    let arg_clones: Vec<String> =
                        args.iter().map(|a| format!("({}).clone()", a)).collect();
                    format!(
                        "crate::__ifa_call_odu({}, {:?}, &[{}])",
                        domain_id,
                        method,
                        arg_clones.join(", ")
                    )
                } else {
                    format!(
                        "compile_error!(\"ifa-transpiler: {}.{}({}) has no Rust mapping\")",
                        domain_str,
                        method,
                        args.join(", ")
                    )
                }
            }
        }
    }
}

fn is_bridged_odu_method(domain: ifa_types::domain::OduDomain, method: &str) -> bool {
    use ifa_types::domain::OduDomain;
    // Merged hardware/OS methods in Ogbe, Odi, and Obara dispatch via StdRegistry.
    if domain == OduDomain::Ogbe
        && matches!(
            method,
            "num_cores"
                | "cores"
                | "total_memory"
                | "mem_total"
                | "available_memory"
                | "mem_available"
                | "igba"
                | "uptime"
        )
    {
        return true;
    }
    if domain == OduDomain::Odi
        && matches!(
            method,
            "kv_si"
                | "kv_open"
                | "kv_gba"
                | "kv_get"
                | "kv_fi"
                | "kv_set"
                | "kv_pa"
                | "kv_delete"
                | "kv_del"
                | "kv_di"
                | "kv_compact"
        )
    {
        return true;
    }
    if domain == OduDomain::Obara
        && matches!(
            method,
            "positive"
                | "rere"
                | "negative"
                | "odi"
                | "nonzero"
                | "kiiodo"
                | "even"
                | "dogba"
                | "odd"
                | "aidogba"
                | "par_product"
                | "par_prod"
                | "par_min"
                | "par_kere"
                | "par_max"
                | "par_tobi"
                | "par_sum"
                | "apapojo"
                | "par_filter"
                | "filter"
                | "par_sort"
                | "sort"
                | "threads"
                | "num_threads"
                | "alloc_buffer"
                | "pinapo"
                | "read_buffer"
                | "kaapo"
                | "write_buffer"
                | "koapo"
                | "par_map"
                | "map"
                | "par_reduce"
                | "reduce"
                | "configure"
                | "to"
        )
    {
        return true;
    }
    // Osa coroutine/future-combinator methods rely on VM bytecode closures/futures.
    if domain == OduDomain::Osa
        && matches!(
            method,
            "ise"
                | "gbogbo"
                | "all"
                | "egbe"
                | "duro"
                | "jeki"
                | "ije"
                | "race"
                | "pelu_akoko"
                | "pẹlu_akoko"
                | "timeout"
        )
    {
        return false;
    }
    ifa_types::odu_metadata::ODU_METHODS
        .iter()
        .find(|(d, _)| *d == domain)
        .is_some_and(|(_, methods)| {
            methods.iter().any(|m| {
                m.yoruba.eq_ignore_ascii_case(method)
                    || m.english.eq_ignore_ascii_case(method)
                    || m.aliases.iter().any(|a| a.eq_ignore_ascii_case(method))
            })
        })
}
