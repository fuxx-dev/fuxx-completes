//! The `serve` loop: one request per line in, replies out, each flushed at once. Lines are read
//! on a thread, so the loop can also wake when a pushed list is due (M1c) without any input.

use crate::session::Session;
use fuxx_completes_core::protocol::{decode_request, encode_response, Request, Response};
use std::io::{BufRead, ErrorKind, Write};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// `serve_with` on a session set up from this process's environment, reading standard input.
pub fn serve(output: impl Write) -> std::io::Result<()> {
    serve_with(
        Session::from_env(),
        std::io::BufReader::new(std::io::stdin()),
        output,
    )
}

/// Reads LF-terminated lines until EOF, `bye`, or (after an `idlecfg`) that long with no line,
/// when it says `idle` and returns; writes and flushes each reply at once, and a
/// pushed list when its pause is over. Lines that don't decode (including invalid UTF-8) are
/// skipped. A closed output pipe, or a read error, ends the loop quietly with `Ok`.
pub fn serve_with(
    mut session: Session,
    mut input: impl BufRead + Send + 'static,
    mut output: impl Write,
) -> std::io::Result<()> {
    let (tx, rx) = channel::<Vec<u8>>();
    std::thread::spawn(move || loop {
        let mut line = Vec::new();
        match input.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                if line.last() == Some(&b'\n') {
                    line.pop();
                }
                if tx.send(line).is_err() {
                    return;
                }
            }
        }
    });
    let mut send = |reply: Response| -> std::io::Result<bool> {
        match output
            .write_all(&encode_response(&reply))
            .and_then(|()| output.flush())
        {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(false),
            Err(e) => Err(e),
        }
    };
    // The idle clock (the idle-sleep chore, 2026-12-12): off until the adapter sends `idlecfg`;
    // every line read, decodable or not, restarts it.
    let mut idle_after: Option<Duration> = None;
    let mut last_line = Instant::now();
    loop {
        let idle_due = idle_after.map(|after| last_line + after);
        let list_due = session.next_deadline();
        let due = match (list_due, idle_due) {
            (Some(l), Some(i)) => Some(l.min(i)),
            (l, i) => l.or(i),
        };
        let line = match due {
            Some(due) => match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    if idle_due.is_some_and(|i| now >= i) {
                        send(Response::Idle)?;
                        return Ok(());
                    }
                    if let Some(list) = session.tick(now) {
                        if !send(list)? {
                            return Ok(());
                        }
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
            None => match rx.recv() {
                Ok(line) => line,
                Err(_) => return Ok(()),
            },
        };
        last_line = Instant::now();
        let reply = match decode_request(&line) {
            Ok(Request::Bye) => return Ok(()),
            Ok(Request::IdleConfig { after }) => {
                idle_after = (!after.is_zero()).then_some(after);
                continue;
            }
            Ok(req) => session.handle(req),
            Err(err) => session.handle_error(err),
        };
        if let Some(reply) = reply {
            if !send(reply)? {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const US: char = '\u{1f}';

    fn hello() -> String {
        format!("hello{US}1{US}zsh{US}5.9{US}zsh{US}{US}autosuggestions\n")
    }
    fn suggest(id: u64) -> String {
        format!("suggest{US}{id}{US}async{US}0{US}/{US}git\n")
    }
    fn run(input: &[u8]) -> String {
        let mut out = Vec::new();
        serve_with(
            Session::new(None, None),
            Cursor::new(input.to_vec()),
            &mut out,
        )
        .unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn serves_lines_until_eof() {
        let out = run(format!("{}{}", hello(), suggest(1)).as_bytes());
        assert_eq!(out, format!("ready{US}1\nsuggestion{US}1{US}\n"));
    }

    #[test]
    fn bye_stops_reading() {
        let out = run(format!("{}bye\n{}", hello(), suggest(1)).as_bytes());
        assert_eq!(out, format!("ready{US}1\n"));
    }

    /// Output the test can read while `serve_with` still runs on its thread.
    #[derive(Clone, Default)]
    struct Shared(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl Shared {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    /// Serves on a pipe that stays open (no EOF) until the returned writer is dropped.
    fn live() -> (
        std::io::PipeWriter,
        Shared,
        std::thread::JoinHandle<std::io::Result<()>>,
    ) {
        let (r, w) = std::io::pipe().unwrap();
        let out = Shared::default();
        let o = out.clone();
        let h = std::thread::spawn(move || {
            serve_with(Session::new(None, None), std::io::BufReader::new(r), o)
        });
        (w, out, h)
    }

    fn idlecfg(secs: u64) -> String {
        format!("idlecfg{US}{secs}\n")
    }

    #[test]
    fn idle_after_the_configured_time_says_idle_and_exits() {
        let (mut w, out, h) = live();
        w.write_all(format!("{}{}", hello(), idlecfg(1)).as_bytes())
            .unwrap();
        let end = Instant::now() + std::time::Duration::from_millis(2500);
        while !h.is_finished() && Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(h.is_finished(), "still serving: {:?}", out.text());
        h.join().unwrap().unwrap();
        assert_eq!(out.text(), format!("ready{US}1\nidle\n"));
    }

    #[test]
    fn a_line_restarts_the_idle_clock() {
        let (mut w, out, h) = live();
        w.write_all(format!("{}{}", hello(), idlecfg(1)).as_bytes())
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
        w.write_all(b"\xff\xff\n").unwrap(); // not even decodable: still a sign of life
        std::thread::sleep(std::time::Duration::from_millis(900));
        assert!(!out.text().contains("idle"), "{:?}", out.text());
        assert!(!h.is_finished());
        drop(w);
        h.join().unwrap().unwrap();
    }

    #[test]
    fn without_idlecfg_it_never_says_idle() {
        let (mut w, out, h) = live();
        w.write_all(hello().as_bytes()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(!h.is_finished());
        assert_eq!(out.text(), format!("ready{US}1\n"));
        drop(w);
        h.join().unwrap().unwrap();
    }

    #[test]
    fn idlecfg_zero_never_sleeps() {
        let (mut w, out, h) = live();
        w.write_all(format!("{}{}{}", hello(), idlecfg(1), idlecfg(0)).as_bytes())
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(!h.is_finished());
        assert_eq!(out.text(), format!("ready{US}1\n"));
        drop(w);
        h.join().unwrap().unwrap();
    }

    #[test]
    fn garbage_line_is_skipped_and_serving_continues() {
        let mut input = b"\xff\xff\n".to_vec();
        input.extend(suggest(3).as_bytes());
        let out = run(&input);
        assert_eq!(out, format!("suggestion{US}3{US}\n"));
    }
}
