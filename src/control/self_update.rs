//! Updates the installed program with one click from the notice of a newer
//! version (#576). The new program is downloaded beside the old one, checked
//! against the SHA-256 published with it, and only then put in its place by
//! two renames. The old one stays as `previous` until the new one has started:
//! a helper, run from the old program, starts the new one and puts the old one
//! back if it does not answer. Every failure leaves a program that opens.
//!
//! No text from the network reaches a command line: the arguments are fixed
//! here and the paths come from the installer's folder.

use super::ipc;
use super::update_check::{self, Route};
use crate::config::settings::WindowMode;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Why an update did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No answer, a cut download, or more bytes than a release has.
    Download,
    /// The SHA-256 is missing or does not match, or the archive has no program.
    Damaged,
    /// Nothing could be written beside the program: a full disk or no permission.
    Disk,
    /// The new version did not start, and the previous one is back.
    Start,
    /// The learner closed the notice: nothing to tell.
    Cancelled,
}

/// The files of one update, all in the installer's folder: the program, the
/// archive while it downloads, the new program while it waits, and the one it
/// replaced while the new one starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub exe: PathBuf,
    pub part: PathBuf,
    pub new: PathBuf,
    pub previous: PathBuf,
}

impl Files {
    pub fn in_dir(dir: &Path) -> Files {
        let program = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Files {
            exe: program("snowlearner"),
            part: dir.join("snowlearner.part"),
            new: program("snowlearner.new"),
            previous: program("snowlearner.previous"),
        }
    }

    /// The files of the installer's folder, whatever program is running.
    fn installed() -> Option<Files> {
        let dir = update_check::install_dir()?.canonicalize().ok()?;
        Some(Files::in_dir(&crate::config::paths::plain(dir)))
    }

    /// The files of the running program, when it is the one the installer put in place.
    pub fn here() -> Option<Files> {
        (Route::here() != Route::ReleasePage).then(Files::installed).flatten()
    }
}

/// Whether the notice offers "Update": only to the copy the installer put in
/// place, never to a build made while developing, and only where releases
/// have an archive for this system.
pub fn offered(installed: bool, developing: bool, archive: bool) -> bool {
    installed && !developing && archive
}

/// How far a download goes before it counts as failed.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    connect: Duration,
    /// From the request to the head of the answer.
    response: Duration,
    /// The whole body: about 10 MB, on a slow line.
    body: Duration,
    /// Bytes of the archive, and of the program in it. A release has about 10 MB of each.
    archive: u64,
    program: u64,
}

pub const LIMITS: Limits = Limits {
    connect: Duration::from_secs(5),
    response: Duration::from_secs(15),
    body: Duration::from_secs(600),
    archive: 100 << 20,
    program: 200 << 20,
};

/// Downloads the newest release's program for this system and leaves it,
/// complete and checked, as `files.new`. `progress` gets the bytes so far and
/// the total, when the server says it. On any failure nothing is left behind
/// and the program is as it was.
pub fn stage(files: &Files, cancel: &AtomicBool, progress: impl FnMut(u64, Option<u64>)) -> Result<(), Failure> {
    let archive = update_check::ARCHIVE.ok_or(Failure::Download)?;
    stage_from(&update_check::base(), archive, files, LIMITS, cancel, progress)
}

fn stage_from(
    base: &str,
    archive: &str,
    files: &Files,
    limits: Limits,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), Failure> {
    let staged = (|| {
        // A folder that cannot take a new file fails here, before any request. The file is
        // left for the download to write over; the end of this function removes it.
        File::create(&files.part).map_err(|_| Failure::Disk)?;
        let agent = agent(base, limits);
        let url = |file: &str| format!("{}/{file}", base.trim_end_matches('/'));
        let expected = checksum(&agent, &url(&format!("{archive}.sha256")))?;
        let got = download(&agent, &url(archive), &files.part, limits.archive, cancel, &mut progress)?;
        if got != expected {
            return Err(Failure::Damaged);
        }
        unpack(&files.part, archive, &files.new, limits.program)
    })();
    let _ = fs::remove_file(&files.part);
    if staged.is_err() {
        let _ = fs::remove_file(&files.new);
    }
    staged
}

fn agent(base: &str, limits: Limits) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(limits.connect))
        .timeout_recv_response(Some(limits.response))
        .timeout_recv_body(Some(limits.body))
        .https_only(base.starts_with("https://"))
        .max_idle_connections(0)
        .user_agent("snowlearner")
        .build()
        .into()
}

/// The SHA-256 published beside the archive. A missing file is a damaged
/// release, not a network trouble: trying again does not help.
fn checksum(agent: &ureq::Agent, url: &str) -> Result<[u8; 32], Failure> {
    let reply = match agent.get(url).call() {
        Ok(reply) => reply,
        Err(ureq::Error::StatusCode(404)) => return Err(Failure::Damaged),
        Err(_) => return Err(Failure::Download),
    };
    let mut text = Vec::new();
    reply.into_body().into_reader().take(4096).read_to_end(&mut text).map_err(|_| Failure::Download)?;
    expected_sha256(&String::from_utf8_lossy(&text)).ok_or(Failure::Damaged)
}

/// The SHA-256 of a `.sha256` file as `sha256sum` writes it: 64 hex digits,
/// then the file's name. Anything else is no checksum.
pub fn expected_sha256(text: &str) -> Option<[u8; 32]> {
    let hex = text.split_whitespace().next()?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut sum = [0; 32];
    for (i, byte) in sum.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(sum)
}

/// Writes the body of `url` to `to` and returns its SHA-256.
fn download(
    agent: &ureq::Agent,
    url: &str,
    to: &Path,
    most: u64,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<[u8; 32], Failure> {
    let reply = agent.get(url).call().map_err(|_| Failure::Download)?;
    let total = reply.body().content_length();
    if total.is_some_and(|total| total > most) {
        return Err(Failure::Download);
    }
    let mut file = File::create(to).map_err(|_| Failure::Disk)?;
    let mut body = reply.into_body().into_reader();
    let mut sha = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0; 64 << 10];
    let mut done = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Failure::Download),
        };
        done += n as u64;
        if done > most {
            return Err(Failure::Download);
        }
        sha.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|_| Failure::Disk)?;
        progress(done, total);
    }
    if total.is_some_and(|total| total != done) {
        return Err(Failure::Download);
    }
    file.sync_all().map_err(|_| Failure::Disk)?;
    Ok(sha.finish().as_ref().try_into().expect("a SHA-256 has 32 bytes"))
}

/// Where the program is in the release's archive: in a folder named after it,
/// as `.github/actions/package` builds it. Only Windows has a zip.
fn program_in(archive: &str) -> String {
    let folder = archive.trim_end_matches(".tar.gz").trim_end_matches(".zip");
    let program = if archive.ends_with(".zip") { "snowlearner.exe" } else { "snowlearner" };
    format!("{folder}/{program}")
}

/// Takes the program out of the downloaded archive into `to`, ready to run.
fn unpack(archive_file: &Path, archive: &str, to: &Path, most: u64) -> Result<(), Failure> {
    let inside = program_in(archive);
    let mut source = File::open(archive_file).map_err(|_| Failure::Disk)?;
    let found = if archive.ends_with(".zip") {
        zip_entry(&mut source, &inside)
    } else {
        tar_entry(flate2::read::GzDecoder::new(BufReader::new(source)), &inside)
            .map(|entry| entry.map(|(read, size)| (Box::new(read) as Box<dyn Read>, size)))
    };
    let (mut entry, size) = found.ok().flatten().ok_or(Failure::Damaged)?;
    if size > most {
        return Err(Failure::Damaged);
    }
    let mut out = File::create(to).map_err(|_| Failure::Disk)?;
    let mut buf = vec![0; 64 << 10];
    let mut copied = 0;
    loop {
        let n = match entry.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Failure::Damaged),
        };
        copied += n as u64;
        if copied > size {
            return Err(Failure::Damaged);
        }
        out.write_all(&buf[..n]).map_err(|_| Failure::Disk)?;
    }
    if copied != size {
        return Err(Failure::Damaged);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        out.set_permissions(fs::Permissions::from_mode(0o755)).map_err(|_| Failure::Disk)?;
    }
    out.sync_all().map_err(|_| Failure::Disk)
}

/// The regular file `name` of a tar stream, and its size.
fn tar_entry<R: Read>(mut tar: R, name: &str) -> io::Result<Option<(io::Take<R>, u64)>> {
    let mut header = [0u8; 512];
    loop {
        tar.read_exact(&mut header)?;
        if header.iter().all(|&b| b == 0) {
            return Ok(None);
        }
        let field = |at: usize, len: usize| {
            let f = &header[at..at + len];
            &f[..f.iter().position(|&b| b == 0).unwrap_or(len)]
        };
        let size = std::str::from_utf8(field(124, 12))
            .ok()
            .and_then(|s| u64::from_str_radix(s.trim(), 8).ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "tar: size"))?;
        let mut path = field(0, 100).to_vec();
        if &header[257..262] == b"ustar" && !field(345, 155).is_empty() {
            path = [field(345, 155), b"/", &path].concat();
        }
        let path = path.strip_prefix(b"./").unwrap_or(&path);
        if matches!(header[156], b'0' | 0) && path == name.as_bytes() {
            return Ok(Some((tar.take(size), size)));
        }
        io::copy(&mut (&mut tar).take(size.div_ceil(512) * 512), &mut io::sink())?;
    }
}

/// The file `name` of a zip archive, as its central directory has it, and its size.
fn zip_entry<'a>(zip: &'a mut File, name: &str) -> io::Result<Option<(Box<dyn Read + 'a>, u64)>> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("zip: {what}"));
    let number = |bytes: &[u8], at: usize, len: usize| -> io::Result<u64> {
        let b = bytes.get(at..at + len).ok_or_else(|| bad("short"))?;
        Ok(b.iter().rev().fold(0, |n, &byte| n << 8 | u64::from(byte)))
    };
    let len = zip.seek(SeekFrom::End(0))?;
    let tail = len.min(22 + 0xffff);
    zip.seek(SeekFrom::Start(len - tail))?;
    let mut end = vec![0; tail as usize];
    zip.read_exact(&mut end)?;
    let at = end.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(|| bad("no end"))?;
    let (entries, size, offset) = (number(&end, at + 10, 2)?, number(&end, at + 12, 4)?, number(&end, at + 16, 4)?);
    zip.seek(SeekFrom::Start(offset))?;
    let mut central = vec![0; size as usize];
    zip.read_exact(&mut central)?;
    let mut p = 0;
    for _ in 0..entries {
        if central.get(p..p + 4) != Some(b"PK\x01\x02") {
            return Err(bad("entry"));
        }
        let method = number(&central, p + 10, 2)?;
        let (packed, unpacked) = (number(&central, p + 20, 4)?, number(&central, p + 24, 4)?);
        let (n, extra, comment) =
            (number(&central, p + 28, 2)?, number(&central, p + 30, 2)?, number(&central, p + 32, 2)?);
        let local = number(&central, p + 42, 4)?;
        let entry = central.get(p + 46..p + 46 + n as usize).ok_or_else(|| bad("name"))?;
        if String::from_utf8_lossy(entry).replace('\\', "/") == name {
            let mut head = [0; 30];
            zip.seek(SeekFrom::Start(local))?;
            zip.read_exact(&mut head)?;
            if &head[..4] != b"PK\x03\x04" {
                return Err(bad("local entry"));
            }
            let skip = number(&head, 26, 2)? + number(&head, 28, 2)?;
            zip.seek(SeekFrom::Start(local + 30 + skip))?;
            let data = zip.take(packed);
            return match method {
                0 => Ok(Some((Box::new(data), unpacked))),
                8 => Ok(Some((Box::new(flate2::read::DeflateDecoder::new(data)), unpacked))),
                _ => Err(bad("method")),
            };
        }
        p += 46 + (n + extra + comment) as usize;
    }
    Ok(None)
}

// ---------------------------------------------------------------- the hand-over

/// How long the helper waits for each part of the hand-over.
#[derive(Debug, Clone, Copy)]
pub struct Trial {
    /// For the app to close and free its port.
    pub leave: Duration,
    /// For the new version to answer on that port: its first start may be
    /// slow while the antivirus reads it.
    pub answer: Duration,
    /// Still running this long after its answer: its window opened.
    pub settle: Duration,
}

pub const TRIAL: Trial =
    Trial { leave: Duration::from_secs(60), answer: Duration::from_secs(60), settle: Duration::from_secs(5) };

/// How long a started version keeps `previous` before removing it: longer
/// than the helper can still decide to put it back.
pub const PREVIOUS_KEPT: Duration = Duration::from_secs(60 + 5 + 30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Wait,
    Started,
    Failed,
}

impl Trial {
    /// What the helper makes of the new version `elapsed` after starting it:
    /// it `exited`, and `answered` that long after its start.
    pub fn judge(&self, elapsed: Duration, exited: bool, answered: Option<Duration>) -> Verdict {
        match answered {
            _ if exited => Verdict::Failed,
            Some(at) if elapsed >= at + self.settle => Verdict::Started,
            None if elapsed >= self.answer => Verdict::Failed,
            _ => Verdict::Wait,
        }
    }
}

/// Puts the staged program in place and keeps the running one as `previous`.
/// Both are renames in one folder, which a running program allows on Windows
/// too; when the second one fails, the first is undone.
pub fn swap(files: &Files) -> io::Result<()> {
    fs::rename(&files.exe, &files.previous)?;
    fs::rename(&files.new, &files.exe).inspect_err(|_| {
        let _ = fs::rename(&files.previous, &files.exe);
    })
}

/// Undoes [`swap`]: the new program goes, the previous one is back in place.
/// Retried for a while: Windows may hold a program a moment after it exits (#85).
pub fn restore(files: &Files, within: Duration) -> io::Result<()> {
    let deadline = Instant::now() + within;
    loop {
        let away = match fs::rename(&files.exe, &files.new) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => fs::rename(&files.previous, &files.exe),
        };
        match away {
            Ok(()) => break,
            Err(e) if Instant::now() >= deadline => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    let _ = fs::remove_file(&files.new);
    Ok(())
}

/// `mode` as the command line takes it.
pub fn mode_arg(mode: WindowMode) -> String {
    clap::ValueEnum::to_possible_value(&mode).map_or_else(|| "auto".into(), |v| v.get_name().to_string())
}

/// Starts `program` with fixed `args`, with no window of its own on Windows.
fn launch(program: &Path, args: &[&str]) -> io::Result<Child> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn()
}

/// What the app does once the new program is staged and no lesson runs: puts
/// it in place and starts the helper from the previous program. On `Ok` the
/// app closes; on a failure the files are as they were and the app stays.
pub fn hand_over(files: &Files, port: u16, mode: &str) -> Result<(), Failure> {
    swap(files).map_err(|_| Failure::Disk)?;
    let port = port.to_string();
    match launch(&files.previous, &["finish-update", "--port", &port, "--mode", mode]) {
        Ok(_) => Ok(()),
        Err(_) => {
            let _ = restore(files, Duration::from_secs(5));
            Err(Failure::Start)
        }
    }
}

/// How the helper ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The new version is running.
    Started,
    /// It did not start: the previous one is back, started again.
    Restored,
    /// The app never closed: the files are back as they were.
    Stayed,
}

/// The helper (`snowlearner finish-update`), run from the previous program
/// once the app closes: starts the new version in the same `mode` and puts the
/// previous one back if it does not start.
pub fn finish(port: u16, mode: &str) -> anyhow::Result<Outcome> {
    let files = Files::installed().ok_or_else(|| anyhow::anyhow!("no installer folder"))?;
    let me = std::env::current_exe()?.canonicalize()?;
    if files.previous.canonicalize().ok() != Some(me) {
        anyhow::bail!("no update to finish: this is not {}", files.previous.display());
    }
    Ok(finish_with(&files, port, mode, TRIAL))
}

fn finish_with(files: &Files, port: u16, mode: &str, trial: Trial) -> Outcome {
    let note = |said: &str| crate::speech::trace::line(format_args!("update: {said}"));
    let deadline = Instant::now() + trial.leave;
    while ipc::claim(port).is_err() {
        if Instant::now() >= deadline {
            note("the app did not close; nothing changed");
            let _ = restore(files, Duration::from_secs(5));
            return Outcome::Stayed;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if let Ok(mut new) = launch(&files.exe, &["--mode", mode]) {
        let started = Instant::now();
        let mut answered = None;
        loop {
            let exited = !matches!(new.try_wait(), Ok(None));
            if answered.is_none() && !exited && ipc::answers(port) {
                answered = Some(started.elapsed());
            }
            match trial.judge(started.elapsed(), exited, answered) {
                Verdict::Wait => std::thread::sleep(Duration::from_millis(250)),
                Verdict::Started => {
                    note("the new version started");
                    return Outcome::Started;
                }
                Verdict::Failed => {
                    let _ = new.kill();
                    let _ = new.wait();
                    break;
                }
            }
        }
    }
    note("the new version did not start; putting the previous one back");
    if let Err(e) = restore(files, Duration::from_secs(30)) {
        note(&format!("could not put the previous version back: {e}"));
        return Outcome::Restored;
    }
    if let Err(e) = launch(&files.exe, &["--mode", mode, "--update-failed"]) {
        note(&format!("could not open the previous version again: {e}"));
    }
    Outcome::Restored
}

/// Removes the program a finished update kept. Nothing there is no error.
pub fn remove_previous(files: &Files) -> io::Result<()> {
    match fs::remove_file(&files.previous) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const TGZ: &str = "snowlearner-x86_64-unknown-linux-gnu.tar.gz";
    const ZIP: &str = "snowlearner-x86_64-pc-windows-msvc.zip";
    const QUICK: Limits = Limits {
        connect: Duration::from_secs(2),
        response: Duration::from_secs(2),
        body: Duration::from_secs(3),
        archive: 1 << 20,
        program: 1 << 20,
    };
    const PROGRAM: &[u8] = b"#!/bin/sh\necho new\n";

    fn hex(sum: &[u8]) -> String {
        sum.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn sha256(bytes: &[u8]) -> String {
        hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
    }

    /// A tar.gz with the files given, each as `tar -czf` writes it.
    fn tgz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, body) in files {
            let mut header = [0u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[100..107].copy_from_slice(b"0000755");
            header[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar ");
            header[148..156].copy_from_slice(b"        ");
            let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
            header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
            tar.extend(header);
            tar.extend(*body);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend([0; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    /// A zip with the files given, deflated as `7z a` does.
    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        let le16 = |n: usize| (n as u16).to_le_bytes();
        let le32 = |n: usize| (n as u32).to_le_bytes();
        for (name, body) in files {
            let mut deflate = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            deflate.write_all(body).unwrap();
            let packed = deflate.finish().unwrap();
            let offset = out.len();
            let sizes = [le32(0), le32(packed.len()), le32(body.len())].concat();
            out.extend([b"PK\x03\x04".as_slice(), &le16(20), &le16(0), &le16(8), &le32(0)].concat());
            out.extend([sizes.as_slice(), &le16(name.len()), &le16(0), name.as_bytes(), &packed].concat());
            central.extend([b"PK\x01\x02".as_slice(), &le16(20), &le16(20), &le16(0), &le16(8), &le32(0)].concat());
            central.extend([sizes.as_slice(), &le16(name.len()), &le16(0), &le16(0), &le16(0), &le16(0)].concat());
            central.extend([le32(0).as_slice(), &le32(offset), name.as_bytes()].concat());
        }
        let at = out.len();
        out.extend(&central);
        let count = le16(files.len());
        out.extend([b"PK\x05\x06".as_slice(), &le16(0), &le16(0), &count, &count].concat());
        out.extend([le32(central.len()).as_slice(), &le32(at), &le16(0)].concat());
        out
    }

    /// A release served from this machine: what each path answers, and the requests.
    struct Release {
        base: String,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Release {
        fn serve(files: Vec<(String, Vec<u8>)>) -> Release {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let asked = Arc::new(Mutex::new(Vec::new()));
            let log = asked.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let mut line = String::new();
                    let _ = io::BufRead::read_line(&mut BufReader::new(&stream), &mut line);
                    let path = line.split(' ').nth(1).unwrap_or("/")[1..].to_string();
                    log.lock().unwrap().push(path.clone());
                    let missing = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
                    let reply = files.iter().find(|(name, _)| *name == path).map_or(missing, |(_, r)| r.clone());
                    let _ = stream.write_all(&reply);
                }
            });
            Release { base, asked }
        }

        /// A release with `archive` and its checksum as given.
        fn with(archive: &[u8], sum: &str) -> Release {
            Release::serve(vec![(TGZ.into(), ok(archive)), (format!("{TGZ}.sha256"), ok(sum.as_bytes()))])
        }

        fn good() -> Release {
            let archive = tgz(&[("snowlearner-x86_64-unknown-linux-gnu/snowlearner", PROGRAM)]);
            Release::with(&archive, &format!("{}  {TGZ}\n", sha256(&archive)))
        }

        fn stage(&self, files: &Files) -> Result<(), Failure> {
            stage_from(&self.base, TGZ, files, QUICK, &AtomicBool::new(false), |_, _| {})
        }
    }

    fn ok(body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(), body]
            .concat()
    }

    /// An installed program, and the files of its update.
    fn installed() -> (tempfile::TempDir, Files) {
        let dir = tempfile::tempdir().unwrap();
        let files = Files::in_dir(dir.path());
        fs::write(&files.exe, b"old").unwrap();
        (dir, files)
    }

    /// What is in the folder, by name.
    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    fn untouched(dir: &Path, files: &Files) {
        assert_eq!(fs::read(&files.exe).unwrap(), b"old");
        assert_eq!(listing(dir), [files.exe.file_name().unwrap().to_string_lossy()]);
    }

    // ------------------------------------------------------------ when

    #[test]
    fn only_the_installed_release_build_of_a_system_with_an_archive_offers_it() {
        assert!(offered(true, false, true));
        assert!(!offered(false, false, true), "a copy the installer did not put in place");
        assert!(!offered(true, true, true), "a build made while developing");
        assert!(!offered(true, false, false), "a system no release has an archive for");
        assert!(Files::here().is_none(), "a test binary is not where the installer puts it");
    }

    #[test]
    fn the_mode_goes_as_the_command_line_takes_it() {
        let modes = [(WindowMode::Auto, "auto"), (WindowMode::Window, "window"), (WindowMode::Overlay, "overlay")];
        for (mode, arg) in modes {
            assert_eq!(mode_arg(mode), arg);
        }
    }

    #[test]
    fn the_files_sit_beside_the_program() {
        let files = Files::in_dir(Path::new("bin"));
        let exe = std::env::consts::EXE_SUFFIX;
        assert_eq!(files.exe, Path::new("bin").join(format!("snowlearner{exe}")));
        assert_eq!(files.new, Path::new("bin").join(format!("snowlearner.new{exe}")));
        assert_eq!(files.previous, Path::new("bin").join(format!("snowlearner.previous{exe}")));
        assert_eq!(files.part, Path::new("bin").join("snowlearner.part"));
    }

    // ------------------------------------------------------------ the download

    #[test]
    fn a_good_release_leaves_the_new_program_beside_the_old_one() {
        let (dir, files) = installed();
        let release = Release::good();
        let mut seen = Vec::new();
        let cancel = AtomicBool::new(false);
        stage_from(&release.base, TGZ, &files, QUICK, &cancel, |done, total| seen.push((done, total))).unwrap();
        assert_eq!(fs::read(&files.new).unwrap(), PROGRAM);
        assert_eq!(fs::read(&files.exe).unwrap(), b"old", "the old one is not touched yet");
        assert!(!files.part.exists(), "the archive goes once it is unpacked");
        assert_eq!(listing(dir.path()).len(), 2);
        let (done, total) = *seen.last().unwrap();
        assert_eq!(Some(done), total, "{seen:?}");
        assert_eq!(*release.asked.lock().unwrap(), [format!("{TGZ}.sha256"), TGZ.to_string()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&files.new).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }

    #[test]
    fn a_wrong_or_missing_sha256_replaces_nothing() {
        let archive = tgz(&[("snowlearner-x86_64-unknown-linux-gnu/snowlearner", PROGRAM)]);
        let other = sha256(b"something else");
        for sum in [format!("{other}  {TGZ}\n"), "not a checksum".into(), String::new(), format!("+{}", &other[1..])] {
            let (dir, files) = installed();
            assert_eq!(Release::with(&archive, &sum).stage(&files), Err(Failure::Damaged), "{sum:?}");
            untouched(dir.path(), &files);
        }
        let (dir, files) = installed();
        let no_sum = Release::serve(vec![(TGZ.into(), ok(&archive))]);
        assert_eq!(no_sum.stage(&files), Err(Failure::Damaged));
        assert_eq!(no_sum.asked.lock().unwrap().len(), 1, "no archive without its checksum");
        untouched(dir.path(), &files);
    }

    #[test]
    fn a_missing_archive_a_cut_download_or_no_server_replaces_nothing() {
        let archive = tgz(&[("snowlearner-x86_64-unknown-linux-gnu/snowlearner", PROGRAM)]);
        let sum = (format!("{TGZ}.sha256"), ok(format!("{}  {TGZ}\n", sha256(&archive)).as_bytes()));
        let full = ok(&archive);
        let cut = full[..full.len() - archive.len() / 2].to_vec();
        for (case, archive_reply) in [("missing", None), ("cut", Some(cut))] {
            let (dir, files) = installed();
            let mut served = vec![sum.clone()];
            served.extend(archive_reply.map(|reply| (TGZ.to_string(), reply)));
            assert_eq!(Release::serve(served).stage(&files), Err(Failure::Download), "{case}");
            untouched(dir.path(), &files);
        }
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let (dir, files) = installed();
        let none = stage_from(&format!("http://{closed}"), TGZ, &files, QUICK, &AtomicBool::new(false), |_, _| {});
        assert_eq!(none, Err(Failure::Download));
        untouched(dir.path(), &files);
    }

    #[test]
    fn an_archive_over_the_limit_is_not_downloaded() {
        let (dir, files) = installed();
        let big = vec![7; QUICK.archive as usize + 1];
        let release = Release::with(&big, &format!("{}  {TGZ}", sha256(&big)));
        assert_eq!(release.stage(&files), Err(Failure::Download));
        untouched(dir.path(), &files);
    }

    #[test]
    fn an_archive_without_the_program_or_that_does_not_read_replaces_nothing() {
        let other = tgz(&[("snowlearner-x86_64-unknown-linux-gnu/README.md", b"readme")]);
        let renamed = tgz(&[("elsewhere/snowlearner", PROGRAM)]);
        for archive in [other, renamed, b"not gzip at all".to_vec()] {
            let (dir, files) = installed();
            let sum = format!("{}  {TGZ}", sha256(&archive));
            assert_eq!(Release::with(&archive, &sum).stage(&files), Err(Failure::Damaged));
            untouched(dir.path(), &files);
        }
    }

    #[test]
    fn a_full_disk_replaces_nothing() {
        if !Path::new("/dev/full").exists() {
            return; // only Linux has a disk that is always full
        }
        let (dir, files) = installed();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/dev/full", &files.part).unwrap();
        assert_eq!(Release::good().stage(&files), Err(Failure::Disk));
        untouched(dir.path(), &files);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_without_permission_to_write_replaces_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, files) = installed();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let writable = File::create(dir.path().join("probe")).is_ok();
        let release = Release::good();
        let staged = release.stage(&files);
        let _ = fs::remove_file(dir.path().join("probe"));
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        if writable {
            return; // this user writes anywhere (root in a container): nothing to prove here
        }
        assert_eq!(staged, Err(Failure::Disk));
        assert!(release.asked.lock().unwrap().is_empty(), "no request before the folder is known to take a file");
        untouched(dir.path(), &files);
    }

    #[test]
    fn closing_the_notice_stops_the_download() {
        let (dir, files) = installed();
        let release = Release::good();
        let cancel = AtomicBool::new(true);
        assert_eq!(stage_from(&release.base, TGZ, &files, QUICK, &cancel, |_, _| {}), Err(Failure::Cancelled));
        untouched(dir.path(), &files);
    }

    #[test]
    fn a_secure_address_is_never_left_for_one_that_is_not() {
        let plain = Release::good();
        let error = agent("https://github.com", QUICK).get(format!("{}/x", plain.base)).call().unwrap_err();
        assert!(matches!(error, ureq::Error::RequireHttpsOnly(_)), "{error:?}");
        assert!(plain.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn the_checksum_is_64_hex_digits_and_nothing_else() {
        let sum = sha256(b"x");
        assert_eq!(expected_sha256(&format!("{sum}  file\n")).map(|s| hex(&s)), Some(sum.clone()));
        assert_eq!(expected_sha256(&sum.to_uppercase()).map(|s| hex(&s)), Some(sum.clone()));
        for wrong in [&sum[1..], &format!("{sum}0"), &format!("+{}", &sum[1..]), &format!("é{}", &sum[2..]), ""] {
            assert_eq!(expected_sha256(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_windows_zip_gives_its_program() {
        let dir = tempfile::tempdir().unwrap();
        let program = b"MZ not really a program".repeat(100);
        let inside = "snowlearner-x86_64-pc-windows-msvc/snowlearner.exe";
        let archive = zip(&[("snowlearner-x86_64-pc-windows-msvc/README.md", b"r"), (inside, &program)]);
        let (from, to) = (dir.path().join("a.zip"), dir.path().join("out"));
        fs::write(&from, &archive).unwrap();
        unpack(&from, ZIP, &to, QUICK.program).unwrap();
        assert_eq!(fs::read(&to).unwrap(), program);
        fs::write(&from, zip(&[("other/snowlearner.exe", &program)])).unwrap();
        assert_eq!(unpack(&from, ZIP, &to, QUICK.program), Err(Failure::Damaged));
        assert_eq!(unpack(&from, ZIP, &to, 3), Err(Failure::Damaged), "a program over the limit");
        fs::write(&from, &archive[..archive.len() - 30]).unwrap();
        assert_eq!(unpack(&from, ZIP, &to, QUICK.program), Err(Failure::Damaged), "cut");
    }

    #[test]
    fn the_archives_are_the_ones_the_release_packs() {
        let package = include_str!("../../.github/actions/package/action.yml");
        assert!(
            package.contains("tar -czf \"$name.tar.gz\" \"$name\"") && package.contains("7z a \"$name.zip\" \"$name\"")
        );
        assert!(package.contains("cp target/release/snowlearner.exe \"$name\"/"));
        assert_eq!(program_in(TGZ), "snowlearner-x86_64-unknown-linux-gnu/snowlearner");
        assert_eq!(program_in(ZIP), "snowlearner-x86_64-pc-windows-msvc/snowlearner.exe");
    }

    // ------------------------------------------------------------ the hand-over

    #[test]
    fn the_new_version_must_answer_and_keep_running() {
        let trial = Trial { leave: secs(60), answer: secs(60), settle: secs(5) };
        assert_eq!(trial.judge(secs(1), false, None), Verdict::Wait);
        assert_eq!(trial.judge(secs(3), false, Some(secs(2))), Verdict::Wait, "answered, still settling");
        assert_eq!(trial.judge(secs(7), false, Some(secs(2))), Verdict::Started);
        assert_eq!(trial.judge(secs(4), true, Some(secs(2))), Verdict::Failed, "answered, then closed");
        assert_eq!(trial.judge(secs(1), true, None), Verdict::Failed, "closed at once");
        assert_eq!(trial.judge(secs(60), false, None), Verdict::Failed, "never answered");
        assert!(PREVIOUS_KEPT > TRIAL.answer + TRIAL.settle, "removed only once the helper cannot need it");
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn the_swap_keeps_the_previous_program_and_restore_puts_it_back() {
        let (dir, files) = installed();
        fs::write(&files.new, b"new").unwrap();
        swap(&files).unwrap();
        assert_eq!(fs::read(&files.exe).unwrap(), b"new");
        assert_eq!(fs::read(&files.previous).unwrap(), b"old");
        assert!(!files.new.exists());
        restore(&files, Duration::ZERO).unwrap();
        untouched(dir.path(), &files);
    }

    #[test]
    fn a_swap_with_nothing_staged_undoes_itself() {
        let (dir, files) = installed();
        assert!(swap(&files).is_err());
        untouched(dir.path(), &files);
        assert_eq!(hand_over(&files, 1, "auto"), Err(Failure::Disk));
        untouched(dir.path(), &files);
    }

    #[test]
    fn after_the_trial_the_previous_program_goes() {
        let (dir, files) = installed();
        fs::write(&files.previous, b"old").unwrap();
        remove_previous(&files).unwrap();
        remove_previous(&files).unwrap();
        assert_eq!(listing(dir.path()).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_version_that_closes_at_once_is_replaced_by_the_previous_one() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, files) = installed();
        let said = dir.path().join("said");
        let script = |text: &str| format!("#!/bin/sh\necho \"{text} $*\" >> '{}'\n", said.display());
        fs::write(&files.new, script("new")).unwrap();
        for file in [&files.exe, &files.new] {
            if file == &files.exe {
                fs::write(file, script("old")).unwrap();
            }
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        swap(&files).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let trial = Trial { leave: secs(5), answer: secs(5), settle: secs(1) };
        assert_eq!(finish_with(&files, port, "window", trial), Outcome::Restored);
        assert!(fs::read_to_string(&files.exe).unwrap().contains("old"), "the previous one is back");
        assert!(!files.previous.exists() && !files.new.exists());
        let deadline = Instant::now() + secs(5);
        while fs::read_to_string(&said).unwrap_or_default().lines().count() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let said = fs::read_to_string(&said).unwrap();
        assert_eq!(said.lines().collect::<Vec<_>>(), ["new --mode window", "old --mode window --update-failed"]);
    }

    #[test]
    fn an_app_that_never_closes_keeps_its_version() {
        let (dir, files) = installed();
        fs::write(&files.new, b"new").unwrap();
        swap(&files).unwrap();
        let held = ipc::claim(0).unwrap();
        let port = held.port();
        let trial = Trial { leave: Duration::from_millis(300), answer: secs(5), settle: secs(1) };
        assert_eq!(finish_with(&files, port, "window", trial), Outcome::Stayed);
        untouched(dir.path(), &files);
    }
}
