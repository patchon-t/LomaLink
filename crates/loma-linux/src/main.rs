//! Loma บน Linux: โปรแกรมเบื้องหลัง (`loma run`) และคำสั่งควบคุม

mod clipboard;
mod daemon;
mod ipc;
mod store;

use std::io::IsTerminal;

use anyhow::{Result, anyhow, bail};
use clap::{Parser, Subcommand};
use ipc::{Reply, Request};
use qrcode::{QrCode, render::unicode::Dense1x2};

#[derive(Parser)]
#[command(name = "loma", version, about = "ใช้คลิปบอร์ดร่วมกันทุกเครื่องของคุณ")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// เปิดโปรแกรมเบื้องหลัง
    Run,
    /// แสดง QR ให้อีกเครื่องสแกนเพื่อเข้า Pod
    Pair,
    /// เข้า Pod ของอีกเครื่องด้วยรหัสจาก `loma pair`
    Join {
        /// รหัสที่ขึ้นต้นด้วย LOMA1: ถ้าไม่ใส่จะอ่านจาก stdin เพื่อไม่ให้ค้างในประวัติคำสั่ง
        code: Option<String>,
    },
    /// ดูเครื่องใน Pod
    Status,
    /// ถอดเครื่องออกจาก Pod ด้วยรหัสจาก `loma status`
    Remove { id: String },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let filter =
        tracing_subscriber::EnvFilter::try_from_env("LOMA_LOG").unwrap_or_else(|_| "info,mdns_sd=error".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    runtime.block_on(async {
        match cli.command {
            Command::Run => daemon::run().await,
            Command::Pair => pair().await,
            Command::Join { code } => join(code).await,
            Command::Status => status().await,
            Command::Remove { id } => match ipc::call(&Request::Remove { id }).await?.next().await? {
                Reply::Done => {
                    println!("ถอดเครื่องออกแล้ว");
                    Ok(())
                }
                other => unexpected(other),
            },
        }
    })
}

fn unexpected(reply: Reply) -> Result<()> {
    match reply {
        Reply::Error { message } => bail!(message),
        _ => bail!("คำตอบจากโปรแกรมเบื้องหลังไม่ถูกต้อง"),
    }
}

async fn pair() -> Result<()> {
    let mut replies = ipc::call(&Request::Pair).await?;
    let (code, seconds) = match replies.next().await? {
        Reply::Invite { code, seconds } => (code, seconds),
        other => return unexpected(other),
    };
    let qr = QrCode::new(&code).map_err(|e| anyhow!("สร้าง QR ไม่ได้: {e}"))?.render::<Dense1x2>().build();
    if std::io::stdout().is_terminal() {
        // บังคับดำบนขาว เพราะเทอร์มินัลพื้นมืดทำให้ QR กลับสีและบางแอปสแกนไม่ได้
        for line in qr.lines() {
            println!("\x1b[30;107m{line}\x1b[0m");
        }
    }
    println!("{code}\n");
    println!("สแกน QR ด้วยแอป Loma ภายใน {seconds} วินาที ใครเห็น QR นี้ก็เข้า Pod ของคุณได้ อย่าส่งให้คนอื่น");
    match replies.next().await? {
        Reply::Paired { name } => {
            println!("จับคู่กับ {name} แล้ว");
            Ok(())
        }
        other => unexpected(other),
    }
}

async fn join(code: Option<String>) -> Result<()> {
    let code = match code {
        Some(code) => code,
        None => {
            eprintln!("วางรหัสจับคู่แล้วกด Enter:");
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line
        }
    };
    match ipc::call(&Request::Join { code }).await?.next().await? {
        Reply::Paired { name } => {
            println!("จับคู่กับ {name} แล้ว");
            Ok(())
        }
        other => unexpected(other),
    }
}

async fn status() -> Result<()> {
    let Reply::Status { name, port, peers } = (match ipc::call(&Request::Status).await?.next().await? {
        reply @ Reply::Status { .. } => reply,
        other => return unexpected(other),
    }) else {
        unreachable!()
    };
    println!("เครื่องนี้: {name} (พอร์ต {port})");
    if peers.is_empty() {
        println!("ยังไม่มีเครื่องอื่น ใช้ loma pair เพื่อจับคู่");
    }
    for p in peers {
        println!("{}  {}  {}", p.id, if p.connected { "เชื่อมอยู่" } else { "ออฟไลน์" }, p.name);
    }
    Ok(())
}
