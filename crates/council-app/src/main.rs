//! واجهة سطر الأوامر: `council serve [--config council.toml] [--db council.db] [--port 7878] [--open]`.

use council_app::server::{self, App};
use council_app::{parse_config, Engine};
use council_llm::{OpenAiCompatible, Provider};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

const USAGE: &str =
    "الاستعمال: council serve [--config council.toml] [--db council.db] [--port 7878] [--open]";

struct Args {
    config: PathBuf,
    db: PathBuf,
    port: u16,
    open: bool,
}

fn parse_args() -> Result<Args, ()> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(String::as_str) != Some("serve") {
        eprintln!("{USAGE}");
        return Err(());
    }
    let mut args = Args {
        config: PathBuf::from("council.toml"),
        db: PathBuf::from("council.db"),
        port: 7878,
        open: false,
    };
    let mut i = 1;
    while i < argv.len() {
        let arg = &argv[i];
        let (name, inline_value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let take_value = |i: &mut usize| -> Result<String, ()> {
            if let Some(value) = &inline_value {
                return Ok(value.clone());
            }
            *i += 1;
            argv.get(*i).cloned().ok_or(())
        };
        match name {
            "--config" => {
                let value = take_value(&mut i).map_err(|()| {
                    eprintln!("{USAGE}");
                })?;
                args.config = PathBuf::from(value);
            }
            "--db" => {
                let value = take_value(&mut i).map_err(|()| {
                    eprintln!("{USAGE}");
                })?;
                args.db = PathBuf::from(value);
            }
            "--port" => {
                let text = take_value(&mut i).map_err(|()| {
                    eprintln!("{USAGE}");
                })?;
                args.port = text.parse::<u16>().map_err(|_| {
                    eprintln!("{USAGE}");
                })?;
            }
            "--open" => args.open = true,
            _ => {
                eprintln!("{USAGE}");
                return Err(());
            }
        }
        i += 1;
    }
    Ok(args)
}

/// يفتح المتصفح الافتراضي؛ إن تعذر يبقى الرابط المطبوع.
fn open_browser(url: &str) {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    let _ = command.arg(url).spawn();
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(()) => return ExitCode::from(2),
    };

    let config_text = match std::fs::read_to_string(&args.config) {
        Ok(text) => text,
        Err(_) => {
            eprintln!("تعذّرت قراءة ملف الإعداد. تأكد من وجوده ثم أعد التشغيل.");
            return ExitCode::FAILURE;
        }
    };
    let config = match parse_config(&config_text) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("إعداد غير صالح: {error}");
            return ExitCode::FAILURE;
        }
    };

    let mut providers: BTreeMap<String, Arc<dyn Provider>> = BTreeMap::new();
    for member in &config.members {
        let key = match std::env::var(&member.api_key_env) {
            Ok(key) if !key.is_empty() => key,
            _ => {
                eprintln!(
                    "متغير البيئة {} غير مضبوط. ضع فيه مفتاح المزوّد ثم أعد التشغيل.",
                    member.api_key_env
                );
                return ExitCode::FAILURE;
            }
        };
        let provider = match OpenAiCompatible::new(&member.base_url, key, Duration::from_secs(180))
        {
            Ok(provider) => provider,
            Err(_) => {
                eprintln!("عنوان مزوّد غير صالح للعضو {}.", member.id);
                return ExitCode::FAILURE;
            }
        };
        providers.insert(member.id.clone(), Arc::new(provider) as Arc<dyn Provider>);
    }

    let engine = match Engine::new(config, providers) {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("تعذّر إنشاء المجلس: {error}");
            return ExitCode::FAILURE;
        }
    };

    let token = match server::new_token() {
        Ok(token) => token,
        Err(_) => {
            eprintln!("تعذّر إنشاء رمز الجلسة.");
            return ExitCode::FAILURE;
        }
    };

    let listener = match TcpListener::bind(("127.0.0.1", args.port)).await {
        Ok(listener) => listener,
        Err(_) => {
            eprintln!("تعذّر الاستماع على المنفذ {}.", args.port);
            return ExitCode::FAILURE;
        }
    };
    let port = listener
        .local_addr()
        .map(|addr| addr.port())
        .unwrap_or(args.port);
    println!("http://127.0.0.1:{port}/#token={token}");
    let _ = std::io::stdout().flush();
    if args.open {
        open_browser(&format!("http://127.0.0.1:{port}/#token={token}"));
    }

    let app = App {
        db: args.db,
        engine: Arc::new(engine),
        token,
    };
    match server::serve(app, listener).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("توقف الخادم بخطأ.");
            ExitCode::FAILURE
        }
    }
}
