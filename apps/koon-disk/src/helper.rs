//! One authenticated child, one request at a time. Only workers wait for IPC.
use crate::partitions::resize::{self, Bounds, ResizePartition};
use crate::{disks::Drive, partitions, smart};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
    sync::Mutex,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Request {
    Smart(Drive),
    ResizeBounds(Drive, String),
    ResizePartition(Drive, ResizePartition),
    Write(Drive, partitions::Request),
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Ready,
    Bounds(Bounds),
    Stage(String),
    Report(Box<smart::Report>),
    Done,
    Error(String),
}

const LIMIT: u64 = 1024 * 1024;
fn send(mut out: impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut out, value)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn frame(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    if input.take(LIMIT).read_until(b'\n', &mut bytes)? == 0 {
        return Ok(None);
    }
    if bytes.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(bytes))
}

fn dispatch(request: Request, out: &mut impl Write) -> Result<Reply, String> {
    match request {
        Request::ResizeBounds(disk, target) => resize::bounds(&disk, &target).map(Reply::Bounds),
        Request::ResizePartition(disk, req) => {
            resize::execute(&disk, &req, |stage| {
                let _ = send(&mut *out, &Reply::Stage(stage.into()));
            })?;
            Ok(Reply::Done)
        }
        Request::Smart(disk) => {
            partitions::verify(&disk)?;
            smart::read(&disk).map(|r| Reply::Report(Box::new(r)))
        }
        Request::Write(disk, operation) => {
            partitions::execute(&disk, &operation, |stage| {
                // A lost progress reader must not interrupt a multi-step write.
                let _ = send(&mut *out, &Reply::Stage(stage.into()));
            })?;
            Ok(Reply::Done)
        }
    }
}

fn serve(mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    send(&mut out, &Reply::Ready)?;
    while let Some(line) = frame(&mut input)? {
        let reply = serde_json::from_slice(&line)
            .map_err(|_| "Geçersiz istek.".to_string())
            .and_then(|req| dispatch(req, &mut out))
            .unwrap_or_else(Reply::Error);
        send(&mut out, &reply)?;
    }
    Ok(())
}

pub fn run() -> io::Result<()> {
    serve(io::stdin().lock(), io::stdout().lock())
}

struct Session {
    process: Child,
    reader: BufReader<ChildStdout>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Child::wait closes the request pipe first, causing EOF in serve.
        let _ = self.process.wait();
    }
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn receive(input: &mut impl BufRead) -> io::Result<Reply> {
    let bytes = frame(input)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn unlock() -> Result<(), String> {
    let mut slot = SESSION.lock().unwrap();
    if slot.is_some() {
        return Ok(());
    }
    let path = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut process = Command::new("/usr/bin/pkexec")
        .arg("--disable-internal-agent")
        .arg(path)
        .arg("--helper")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "pkexec başlatılamadı.")?;
    let reader = BufReader::new(process.stdout.take().unwrap());
    let mut session = Session { process, reader };
    if !matches!(receive(&mut session.reader), Ok(Reply::Ready)) {
        return Err("Yetki alınamadı.".into());
    }
    *slot = Some(session);
    Ok(())
}

pub fn close() {
    if let Ok(mut slot) = SESSION.try_lock() {
        slot.take();
    }
}

pub fn connected() -> bool {
    SESSION.lock().unwrap().is_some()
}

fn exchange(
    session: &mut Session,
    request: &Request,
    mut stage: impl FnMut(String),
) -> io::Result<Reply> {
    send(session.process.stdin.as_mut().unwrap(), request)?;
    loop {
        match receive(&mut session.reader)? {
            Reply::Stage(text) => stage(text),
            reply @ Reply::Error(_) => return Ok(reply),
            reply @ Reply::Report(_) if matches!(request, Request::Smart(_)) => return Ok(reply),
            reply @ Reply::Bounds(_) if matches!(request, Request::ResizeBounds(..)) => {
                return Ok(reply);
            }
            Reply::Done if matches!(request, Request::Write(..) | Request::ResizePartition(..)) => {
                return Ok(Reply::Done);
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

fn call(request: Request, stage: impl FnMut(String)) -> Result<Reply, String> {
    let mut slot = SESSION.lock().unwrap();
    let session = slot.as_mut().ok_or("Önce yetki alın.")?;
    match exchange(session, &request, stage) {
        Ok(Reply::Error(e)) => Err(e),
        Ok(reply) => Ok(reply),
        Err(_) => {
            // Never replay a request whose outcome is unknown.
            slot.take();
            Err("Yetki bağlantısı kesildi. İşlem sonucunu kontrol edin.".into())
        }
    }
}

pub fn read(disk: Drive) -> Result<Box<smart::Report>, String> {
    match call(Request::Smart(disk), |_| {})? {
        Reply::Report(report) => Ok(report),
        _ => unreachable!(),
    }
}

pub fn bounds(disk: Drive, target: String) -> Result<Bounds, String> {
    match call(Request::ResizeBounds(disk, target), |_| {})? {
        Reply::Bounds(b) => Ok(b),
        _ => unreachable!(),
    }
}

pub fn resize(disk: Drive, req: ResizePartition, stage: impl FnMut(String)) -> Result<(), String> {
    call(Request::ResizePartition(disk, req), stage).map(|_| ())
}

pub fn write(
    disk: Drive,
    operation: partitions::Request,
    stage: impl FnMut(String),
) -> Result<(), String> {
    call(Request::Write(disk, operation), stage).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_protocol_and_confirmation() {
        let extent = partitions::Extent {
            start: 1 << 20,
            len: 512 << 20,
        };
        let op = ResizePartition {
            target: "sdb1".into(),
            confirmation: "sdb".into(),
            extent,
        };
        let mut buf = Vec::new();
        send(
            &mut buf,
            &Request::ResizeBounds(Drive::default(), op.target.clone()),
        )
        .unwrap();
        send(&mut buf, &Request::ResizePartition(Drive::default(), op)).unwrap();
        let mut input = buf.as_slice();
        let first: Request = serde_json::from_slice(&frame(&mut input).unwrap().unwrap()).unwrap();
        assert!(matches!(first,Request::ResizeBounds(_,name) if name=="sdb1"));
        let second: Request = serde_json::from_slice(&frame(&mut input).unwrap().unwrap()).unwrap();
        assert!(matches!(&second,Request::ResizePartition(_,r) if r.extent==extent));
        assert_eq!(
            dispatch(second, &mut Vec::new()).err().unwrap(),
            "Aygıt adı eşleşmiyor."
        );
        let b = Bounds {
            current: extent,
            min_bytes: 128 << 20,
            max_bytes: 1024 << 20,
        };
        let mut buf = Vec::new();
        send(&mut buf, &Reply::Bounds(b)).unwrap();
        assert!(matches!(receive(&mut buf.as_slice()),Ok(Reply::Bounds(v)) if v==b));
    }

    fn write_request() -> Request {
        Request::Write(
            Drive {
                name: "sdb".into(),
                sequence: Some(45),
                ..Default::default()
            },
            partitions::Request {
                action: "create".into(),
                target: "sdb".into(),
                confirmation: "wrong".into(),
                filesystem: "ext4".into(),
                label: "Örnek".into(),
                allocation: Some(partitions::Extent {
                    start: 1 << 20,
                    len: 32 << 20,
                }),
            },
        )
    }

    #[test]
    fn requests_round_trip_as_single_lines() {
        let mut buf = Vec::new();
        let disk = Drive {
            model: Some("a\nb".into()),
            ..Default::default()
        };
        send(&mut buf, &Request::Smart(disk.clone())).unwrap();
        send(&mut buf, &write_request()).unwrap();
        let mut input = buf.as_slice();
        let mut next = || serde_json::from_slice(&frame(&mut input).unwrap().unwrap()).unwrap();
        assert!(matches!(next(), Request::Smart(d) if d == disk));
        let Request::Write(d, op) = next() else {
            panic!()
        };
        assert_eq!(d.sequence, Some(45));
        assert_eq!(op.label, "Örnek");
        assert_eq!(op.allocation.unwrap().len, 32 << 20);
        assert!(input.is_empty());
    }

    #[test]
    fn rejects_bad_requests_without_losing_next_frame() {
        let mut input = b"invalid\n{\"Run\":[\"ls\"]}\n".to_vec();
        send(&mut input, &write_request()).unwrap();
        let mut output = Vec::new();
        serve(input.as_slice(), &mut output).unwrap();
        let mut reader = output.as_slice();
        assert!(matches!(receive(&mut reader), Ok(Reply::Ready)));
        for _ in 0..2 {
            assert!(matches!(receive(&mut reader), Ok(Reply::Error(e)) if e == "Geçersiz istek."));
        }
        assert!(
            matches!(receive(&mut reader), Ok(Reply::Error(e)) if e == "Aygıt adı eşleşmiyor.")
        );
        assert!(reader.is_empty());
    }

    #[test]
    fn progress_and_terminal_replies_are_distinct() {
        let mut buf = Vec::new();
        send(&mut buf, &Reply::Stage("Yazılıyor…".into())).unwrap();
        send(&mut buf, &Reply::Done).unwrap();
        let report = serde_json::from_str(r#"{"exit_bits":8}"#).unwrap();
        send(&mut buf, &Reply::Report(report)).unwrap();
        let mut reader = buf.as_slice();
        assert!(matches!(receive(&mut reader), Ok(Reply::Stage(s)) if s == "Yazılıyor…"));
        assert!(matches!(receive(&mut reader), Ok(Reply::Done)));
        assert!(
            matches!(receive(&mut reader), Ok(Reply::Report(r)) if serde_json::to_value(&r).unwrap()["exit_bits"] == 8)
        );
    }

    #[test]
    fn one_child_handles_error_progress_success_then_disconnect() {
        let mut process = Command::new("/bin/sh")
            .args([
                "-c",
                r#"
                read -r first
                echo '{"Error":"Geçersiz etiket"}'
                read -r second
                echo '{"Stage":"Yazılıyor…"}'
                echo '"Done"'
                read -r third
            "#,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(process.stdout.take().unwrap());
        let mut session = Session { process, reader };
        let req = write_request();
        assert!(matches!(
            exchange(&mut session, &req, |_| {}),
            Ok(Reply::Error(_))
        ));
        let mut progress = Vec::new();
        assert!(matches!(
            exchange(&mut session, &req, |s| progress.push(s)),
            Ok(Reply::Done)
        ));
        assert_eq!(progress, ["Yazılıyor…"]);
        assert!(exchange(&mut session, &req, |_| {}).is_err());
    }

    #[test]
    fn rejects_missing_truncated_oversized_or_invalid_replies() {
        assert!(receive(&mut &b""[..]).is_err());
        assert!(receive(&mut &b"\"Done\""[..]).is_err());
        assert!(receive(&mut &b"null\n"[..]).is_err());
        assert!(frame(&mut vec![b' '; LIMIT as usize].as_slice()).is_err());
    }
}
