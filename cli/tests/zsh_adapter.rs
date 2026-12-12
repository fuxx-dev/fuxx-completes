//! The zsh adapter in a real interactive zsh on a pty (temporary HOME, empty environment).

mod common;

use common::{zsh_at_least, ZshHarness, ZshOpts};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const US: char = '\u{1f}';
const MEMO: &str = "memo=fuxx-autosuggestions";

fn git_history() -> ZshOpts {
    ZshOpts {
        history: vec!["git status", "git push origin main"],
        ..Default::default()
    }
}

/// Polls `f` for up to `within`; true as soon as it returns true.
fn poll(within: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + within;
    loop {
        if f() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read_wire(home: &std::path::Path) -> String {
    std::fs::read_to_string(home.join("wire.log")).unwrap_or_default()
}

/// `kill -0` succeeds while the process exists.
fn alive(pid: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Removes terminal escape sequences, `\r` and the `%`-line marker zsh prints before a prompt.
fn printable(screen: &str) -> String {
    let mut out = String::new();
    let mut chars = screen.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    for n in chars.by_ref() {
                        if n == '\u{7}' {
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

#[test]
fn ghost_text_appears_for_a_history_prefix() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    assert_eq!(s.buffer, "git p");
}

#[test]
fn ghost_text_is_dimmed_and_tagged() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    let want = if zsh_at_least("5.9") {
        format!("5 20 fg=8 {MEMO}")
    } else {
        "5 20 fg=8".to_string()
    };
    assert_eq!(s.region_highlight, vec![want]);
}

#[test]
fn highlight_style_is_configurable() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "FUXX_AUTOSUGGESTIONS_HIGHLIGHT_STYLE=fg=red".into(),
        ..git_history()
    });
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    assert_eq!(s.region_highlight.len(), 1);
    assert!(s.region_highlight[0].contains("fg=red"), "{s:?}");
}

#[test]
fn typing_a_non_match_clears_ghost_text() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("x");
    let s = z.wait_state(|s| s.buffer == "git px" && s.postdisplay.is_empty());
    assert!(s.region_highlight.is_empty(), "left over highlight: {s:?}");
}

#[test]
fn foreign_region_highlight_entry_survives() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "_t_init() { region_highlight+=( '0 1 bold' ) }\n\
                   add-zle-hook-widget line-init _t_init"
            .into(),
        ..git_history()
    });
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    // zsh itself moves an entry when text is inserted at or before it (plain zsh turns "0 1 bold"
    // into "5 6 bold" after typing five characters), so look for the entry by its style.
    let bold = |s: &common::LineState| {
        s.region_highlight
            .iter()
            .filter(|e| e.ends_with(" bold"))
            .count()
    };
    assert_eq!(bold(&s), 1, "{s:?}");
    z.send("x");
    let s = z.wait_state(|s| s.buffer == "git px" && s.postdisplay.is_empty());
    assert_eq!(bold(&s), 1, "{s:?}");
    assert_eq!(
        s.region_highlight.len(),
        1,
        "only the foreign entry is left: {s:?}"
    );
}

#[test]
fn prints_nothing_at_startup() {
    let z = ZshHarness::start(git_history());
    let shown = printable(&z.screen_since_start());
    let shown: String = shown
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '%')
        .collect();
    assert_eq!(shown, "READY>", "raw: {:?}", z.screen_since_start());
}

#[test]
fn sends_hello_then_one_suggest_in_flight() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"exec cat > "$HOME/wire.log""#),
        ..Default::default()
    });
    z.send("abc");
    let home = z.home().to_path_buf();
    let hello = format!(
        "hello{US}1{US}zsh{US}{}{US}zsh{US}{}{US}autosuggestions\n",
        zsh_version(),
        z.histfile().display()
    );
    assert!(
        poll(Duration::from_secs(3), || {
            read_wire(&home).contains(&format!("suggest{US}1{US}async{US}1{US}"))
        }),
        "wire: {:?}",
        read_wire(&home)
    );
    // Give the other two keys time to (wrongly) produce more requests.
    std::thread::sleep(Duration::from_millis(300));
    let wire = read_wire(&home);
    assert_eq!(
        wire,
        format!(
            "{hello}idlecfg{US}600\nsuggest{US}1{US}async{US}1{US}{}{US}a{US}\n",
            home.display()
        )
    );
}

fn zsh_version() -> String {
    let out = Command::new(common::zsh_path())
        .args(["-fc", "print -rn -- $ZSH_VERSION"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn missing_binary_stays_silent() {
    let mut z = ZshHarness::start(ZshOpts {
        core_bin: Some(PathBuf::from("/nonexistent")),
        ..git_history()
    });
    z.run("echo hi");
    let screen = z.screen_now();
    assert!(screen.contains("\r\nhi\r\n"), "{screen:?}");
    assert!(!screen.contains("fuxx"), "{screen:?}");
}

#[test]
fn core_killed_mid_session_goes_quiet() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    let pid = s.core_pid.expect("core pid");
    z.send("\x15"); // ^U
    z.wait_state(|s| s.buffer.is_empty());
    Command::new("/bin/kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    z.run("echo hi");
    let screen = z.screen_now();
    assert!(screen.contains("\r\nhi\r\n"), "{screen:?}");
    assert!(!screen.contains("fuxx"), "{screen:?}");
    let lower = screen.to_lowercase();
    for bad in ["error", "not found", "bad", "failed", "no such"] {
        assert!(!lower.contains(bad), "{bad:?} on screen: {screen:?}");
    }
    z.send("git p");
    std::thread::sleep(Duration::from_millis(300));
    let s = z.state();
    assert_eq!(s.buffer, "git p");
    assert_eq!(s.postdisplay, "");
}

#[test]
fn slow_core_never_blocks_typing() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"echo $$ > "$HOME/core.pid"; exec cat > /dev/null"#),
        ..Default::default()
    });
    let t = Instant::now();
    z.run("echo typed");
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "took {:?}",
        t.elapsed()
    );
    assert!(z.screen_now().contains("\r\ntyped\r\n"));
}

#[test]
fn hung_core_is_stopped_after_two_seconds() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"echo $$ > "$HOME/core.pid"; exec cat > /dev/null"#),
        ..Default::default()
    });
    let pidfile = z.home().join("core.pid");
    assert!(poll(Duration::from_secs(3), || pidfile.exists()));
    z.send("e");
    z.wait_state(|s| s.buffer == "e");
    std::thread::sleep(Duration::from_millis(2500));
    z.send("c");
    let pid: u32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        poll(Duration::from_secs(1), || !alive(pid)),
        "hung core {pid} still alive"
    );
}

#[test]
fn adapter_survives_hostile_user_options() {
    // Set before and after the plugin loads, so the options are live whenever our code runs.
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt ksharrays shwordsplit nounset warncreateglobal".into(),
        rc_after: "setopt ksharrays shwordsplit nounset warncreateglobal".into(),
        ..git_history()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.run("echo ok");
    let screen = printable(&z.screen_now()).to_lowercase();
    for bad in [
        "error",
        "not found",
        "bad",
        "failed",
        "no such",
        "parameter",
    ] {
        assert!(!screen.contains(bad), "{bad:?} on screen: {screen:?}");
    }
}

#[test]
fn multiline_buffer_gets_suggestion() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["for i in 1 2\ndo\n  echo $i\ndone"],
        ..Default::default()
    });
    z.send("for i in 1 2");
    // The core reads history in the background after its first request; wait until it has
    // answered, so the newline's own request is not the one that races the load.
    z.wait_state(|s| s.postdisplay == "\ndo\n  echo $i\ndone");
    z.send("\x1b\r"); // self-insert-unmeta: a newline in the buffer
    let s = z.wait_state(|s| s.postdisplay == "do\n  echo $i\ndone");
    assert_eq!(s.buffer, "for i in 1 2\n");
}

#[test]
fn separator_byte_in_buffer_sends_nothing() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"exec cat > "$HOME/wire.log""#),
        ..Default::default()
    });
    z.send("\x16\x1fa"); // ^V then 0x1F, then "a"
    let home = z.home().to_path_buf();
    assert!(poll(Duration::from_secs(3), || read_wire(&home)
        .contains("hello")));
    z.wait_state(|s| s.buffer.ends_with('a') && s.buffer.len() == 2);
    std::thread::sleep(Duration::from_secs(1));
    let wire = read_wire(&home);
    assert!(wire.starts_with("hello"), "{wire:?}");
    assert!(!wire.lines().any(|l| l.starts_with("suggest")), "{wire:?}");
    z.send("\x15"); // ^U
    z.run("echo ok");
    assert!(z.screen_now().contains("\r\nok\r\n"));
}

#[test]
fn sourcing_the_plugin_leaves_user_options_alone() {
    let hostile = "setopt ksharrays shwordsplit nounset extendedglob autocd";
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: hostile.into(),
        rc_after: hostile.into(),
        ..git_history()
    });
    z.run(
        "print -r -- ${options[ksharrays]}:${options[shwordsplit]}:${options[nounset]}:\
${options[extendedglob]}:${options[autocd]}:${options[localoptions]} >| $HOME/opts",
    );
    let opts = std::fs::read_to_string(z.home().join("opts")).unwrap();
    assert_eq!(opts.trim(), "on:on:on:on:on:off");
}

#[test]
fn sourcing_again_keeps_one_working_core() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    let before = z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x15");
    z.wait_state(|s| s.buffer.is_empty());
    z.run("source ~/.zshrc");
    z.send("git p");
    let after = z.wait_state(|s| s.postdisplay == "ush origin main");
    assert_eq!(before.core_pid, after.core_pid);
    assert!(alive(after.core_pid.unwrap()));
    let screen = printable(&z.screen_now()).to_lowercase();
    for bad in ["nested", "error", "not found", "failed"] {
        assert!(!screen.contains(bad), "{bad:?} on screen: {screen:?}");
    }
}

#[test]
fn user_widget_calling_wrapped_widgets_works() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["git 2 foo", "git status", "git push origin main"],
        rc_after: "my-two() { zle backward-delete-char; zle self-insert }\n\
                   zle -N my-two\n\
                   bindkey '^X2' my-two"
            .into(),
        ..Default::default()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x182"); // ^X 2: delete "p", insert "2"
    let s = z.wait_state(|s| s.buffer == "git 2" && s.postdisplay == " foo");
    assert_eq!(s.region_highlight.len(), 1, "{s:?}");
    let screen = z.screen_now().to_lowercase();
    assert!(
        !screen.contains("nested") && !screen.contains("error"),
        "{screen:?}"
    );
}

#[test]
fn without_memo_our_highlight_entries_do_not_pile_up() {
    // Forces the path zsh < 5.9 takes: our entry is found by its exact string only.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "_FUXX_AS_MEMO=0".into(),
        ..git_history()
    });
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    assert_eq!(s.region_highlight, vec!["5 20 fg=8".to_string()]);
    z.send("u");
    let s = z.wait_state(|s| s.buffer == "git pu" && s.postdisplay == "sh origin main");
    assert_eq!(s.region_highlight, vec!["6 20 fg=8".to_string()]);
    z.send("x");
    let s = z.wait_state(|s| s.buffer == "git pux" && s.postdisplay.is_empty());
    assert!(s.region_highlight.is_empty(), "{s:?}");
}

#[test]
fn programs_the_user_runs_do_not_inherit_adapter_fds() {
    // Version gate: zsh below 5.4 has no working close-on-exec for a moved descriptor (`sysopen -o
    // cloexec -u` loses the flag; verified on 5.3.1, fixed upstream 2017-05-23), and plain
    // `exec {fd}` fds are inherited there too, so no plugin code can satisfy this on 5.3.x.
    if !zsh_at_least("5.4") {
        return;
    }
    let mut z = ZshHarness::start(git_history());
    z.run("print -r -- $_FUXX_AS_WFD $_FUXX_AS_RFD $_FUXX_AS_KEEPFD >| $HOME/ours; /bin/ls /dev/fd >| $HOME/fds");
    let ours = std::fs::read_to_string(z.home().join("ours")).unwrap();
    let fds: Vec<String> = std::fs::read_to_string(z.home().join("fds"))
        .unwrap()
        .split_whitespace()
        .map(String::from)
        .collect();
    let ours: Vec<&str> = ours.split_whitespace().collect();
    assert!(!ours.is_empty(), "no adapter fds recorded");
    for n in ours {
        assert!(!fds.iter().any(|f| f == n), "fd {n} inherited: {fds:?}");
    }
}

#[test]
fn a_failed_start_ends_off_stops_the_core_and_leaves_nothing() {
    // Fail the open of our write end after the core was started: the cleanup must still run.
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"echo $$ > "$HOME/core.pid"; exec cat > /dev/null"#),
        rc_before: "mkdir -p $HOME/tmp; export TMPDIR=$HOME/tmp".into(),
        rc_after: "functions -c _fuxx_as_open _t_open\n\
                   _fuxx_as_open() { [[ $1 == w ]] && return 1; _t_open \"$@\" }"
            .into(),
        ..Default::default()
    });
    z.run("print -r -- $_FUXX_AS_STATE >| $HOME/st");
    z.run("echo again");
    let st = std::fs::read_to_string(z.home().join("st")).unwrap();
    assert_eq!(st.trim(), "off");
    let left: Vec<_> = std::fs::read_dir(z.home().join("tmp")).unwrap().collect();
    assert!(left.is_empty(), "temp folders left: {left:?}");
    // The core may have been stopped before its script wrote a pid; if it did, it must be gone.
    if let Ok(text) = std::fs::read_to_string(z.home().join("core.pid")) {
        let pid: u32 = text.trim().parse().unwrap();
        assert!(
            poll(Duration::from_secs(1), || !alive(pid)),
            "core {pid} left running"
        );
    }
    let screen = printable(&z.screen_now()).to_lowercase();
    assert!(
        !screen.contains("fuxx-completes") && !screen.contains("error"),
        "{screen:?}"
    );
}

#[test]
fn ghost_text_is_hidden_while_a_widget_runs() {
    // A redraw inside a widget can draw the line without region_highlight (zsh does so before
    // completion's "do you wish to see all" question), so the ghost text is taken off while the
    // original runs and put back, styled, when the buffer didn't change.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after:
            "my-dump() { zle -R; print -r -- \"$POSTDISPLAY\"$'\\x1f'\"${(pj:\\x1e:)region_highlight}\" >| $HOME/inner }\n\
                   zle -N my-dump\n\
                   bindkey '^X3' my-dump"
                .into(),
        ..git_history()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x183");
    let inner = z.home().join("inner");
    assert!(poll(Duration::from_secs(3), || inner.exists()));
    let seen = std::fs::read_to_string(&inner).unwrap();
    assert_eq!(
        seen.trim_end(),
        format!("{US}"),
        "ghost text shown inside the widget"
    );
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    assert_eq!(s.region_highlight, vec![our_entry(5, 20)], "{s:?}");
}

/// Our highlight entry for ghost text from `start` to `end`, as this zsh writes it.
fn our_entry(start: usize, end: usize) -> String {
    if zsh_at_least("5.9") {
        format!("{start} {end} fg=8 {MEMO}")
    } else {
        format!("{start} {end} fg=8")
    }
}

/// Types `keys` and waits for the ghost text `want`. The core reads the history file in the
/// background, so the very first request of a session can be answered before that read lands;
/// erasing the last key and typing it again asks once more.
fn type_until_ghost(z: &mut ZshHarness, keys: &str, want: &str) {
    z.send(keys);
    for _ in 0..10 {
        if poll(Duration::from_millis(300), || z.state().postdisplay == want) {
            return;
        }
        z.send("\x7f");
        z.send(&keys[keys.len() - 1..]);
    }
    panic!("no ghost text {want:?} for {keys:?}: {:?}", z.state());
}

#[test]
fn tab_completion_question_never_shows_the_ghost_text_as_typed() {
    // LISTMAX=1: any completion with more than one match asks "do you wish to see all". Tab with
    // the cursor at the end accepts the ghost text (design §6), so the cursor is moved onto the
    // command word "c" first: there Tab completes it, with the ghost text still on the line.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "LISTMAX=1".into(),
        history: vec!["c Kerja/zz"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "c K", "erja/zz");
    z.send("\x02\x02"); // ⌃B ⌃B
    z.wait_state(|s| s.cursor == 1);
    let mark = z.screen_now().len();
    z.send("\t");
    assert!(
        poll(Duration::from_secs(3), || z.screen_now()[mark..]
            .contains("do you wish")),
        "no question: {:?}",
        &z.screen_now()[mark..]
    );
    let raw = z.screen_now()[mark..].to_string();
    let before_question = &raw[..raw.find("do you wish").unwrap()];
    assert!(
        !printable(before_question).contains("Kerja"),
        "ghost text drawn as typed before the question: {raw:?}"
    );
    z.send("n");
    // A completion run by Tab leaves the ghost text off until the next edit (design §6).
    let s = z.wait_state(|s| s.buffer == "c K");
    assert_eq!(s.postdisplay, "", "{s:?}");
    assert!(s.region_highlight.is_empty(), "{s:?}");
}

#[test]
fn tab_mid_word_completes_and_the_ghost_stays_off_until_the_next_edit() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["mkfifo /tmp/p"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "mkfif", "o /tmp/p");
    z.send("\x02"); // ⌃B: not at the end, so Tab completes
    z.wait_state(|s| s.cursor == 4);
    z.send("\t"); // the only command named mkfif*: completes to "mkfifo "
    let s = z.wait_state(|s| s.buffer == "mkfifo ");
    std::thread::sleep(Duration::from_millis(400));
    let s2 = z.state();
    assert_eq!(
        s2.postdisplay, "",
        "ghost came back after Tab: {s:?} {s2:?}"
    );
    assert!(s2.region_highlight.is_empty(), "{s2:?}");
    z.send("/");
    let s = z.wait_state(|s| s.postdisplay == "tmp/p");
    assert_eq!(s.region_highlight, vec![our_entry(8, 13)], "{s:?}");
}

#[test]
fn a_request_left_in_flight_by_a_slow_command_does_not_kill_the_core() {
    // The stub answers 2.5 s after each request; the command outlasts the 2 s hang limit.
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(
            r#"US=$(printf '\037'); echo $$ > "$HOME/core.pid"
IFS= read -r hello; printf 'ready%s1\n' "$US"
while IFS=$US read -r kind id rest; do sleep 2.5; printf 'suggestion%s%s%s\n' "$US" "$id" "$US"; done"#,
        ),
        ..Default::default()
    });
    let pidfile = z.home().join("core.pid");
    assert!(poll(Duration::from_secs(3), || pidfile.exists()));
    let pid: u32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    z.send("e");
    z.wait_state(|s| s.buffer == "e");
    z.send("\x15"); // the request for "e" stays in flight (the stub is still sleeping)
    z.run("sleep 2.3"); // Enter with that request in flight; the command outlasts 2 s
    z.send("a"); // first key at the next prompt
    z.wait_state(|s| s.buffer == "a");
    std::thread::sleep(Duration::from_millis(500));
    assert!(alive(pid), "the healthy core was killed");
    let s = z.state();
    assert_eq!(s.core_pid, Some(pid));
    let screen = printable(&z.screen_now()).to_lowercase();
    assert!(!screen.contains("error"), "{screen:?}");
}

#[test]
fn without_zsh_system_pipes_still_work() {
    // zmodload refuses zsh/system, as on a zsh built without it: plain `exec {fd}` is used.
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "zmodload() { [[ $1 == zsh/system ]] && return 1; builtin zmodload \"$@\" }"
            .into(),
        ..git_history()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x15");
    z.run("print -r -- $_FUXX_AS_CLOEXEC >| $HOME/cx");
    let cx = std::fs::read_to_string(z.home().join("cx")).unwrap();
    assert_eq!(cx.trim(), "0");
}

// ---- Task 7: accept, partial accept, clear, End and ⌥→, vi mode ----

/// Types "git p" on the git history and waits for the ghost text.
fn with_ghost(opts: ZshOpts) -> ZshHarness {
    let mut z = ZshHarness::start(opts);
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z
}

/// `bindkey -v` goes in `rc_after` (the harness runs `bindkey -e` after `rc_before`); the test
/// widget's key is bound in both vi keymaps too, so `state()` works in either.
fn vi_opts() -> ZshOpts {
    ZshOpts {
        rc_after: "bindkey -v\n\
                   bindkey -M viins '^[[9999~' _fuxx-test-dump\n\
                   bindkey -M vicmd '^[[9999~' _fuxx-test-dump\n\
                   bindkey -M viins '^X^V' vi-cmd-mode"
            .into(),
        ..git_history()
    }
}

/// Esc needs `KEYTIMEOUT` (10 ms in the harness) to pass before the next key is a command.
fn esc(z: &mut ZshHarness) {
    z.send("\x1b");
    std::thread::sleep(Duration::from_millis(150));
}

/// Command mode by a key other than Esc (`vi_opts` binds ⌃X⌃V, as a user's `jk` would be): Esc
/// drops the ghost text on the way (design §6), another key bound to `vi-cmd-mode` keeps it.
fn to_vicmd(z: &mut ZshHarness) {
    z.send("\x18\x16");
    z.wait_state(|s| s.keymap == "vicmd");
}

fn assert_fully_accepted(s: &common::LineState) {
    assert_eq!(s.buffer, "git push origin main", "{s:?}");
    assert_eq!(s.postdisplay, "", "{s:?}");
    assert!(s.region_highlight.is_empty(), "{s:?}");
}

#[test]
fn right_arrow_accepts_whole_suggestion() {
    let mut z = with_ghost(git_history());
    z.send("\x1b[C");
    let s = z.wait_state(|s| s.buffer == "git push origin main");
    assert_fully_accepted(&s);
    assert_eq!(s.cursor, 20);
}

#[test]
fn ctrl_e_accepts_whole_suggestion() {
    let mut z = with_ghost(git_history());
    z.send("\x05");
    let s = z.wait_state(|s| s.buffer == "git push origin main");
    assert_fully_accepted(&s);
    assert_eq!(s.cursor, 20);
}

#[test]
fn esc_f_accepts_one_word() {
    // zshzle: `forward-word` moves "to the beginning of the next word", so the accepted part keeps
    // the trailing space (parity with zsh-autosuggestions). Ruling (controller, Task 7).
    let mut z = with_ghost(git_history());
    z.send("\x1bf");
    let s = z.wait_state(|s| s.buffer == "git push ");
    assert_eq!(s.postdisplay, "origin main");
    assert_eq!(s.cursor, 9);
    let want = if zsh_at_least("5.9") {
        format!("9 20 fg=8 {MEMO}")
    } else {
        "9 20 fg=8".to_string()
    };
    assert_eq!(s.region_highlight, vec![want]);
}

#[test]
fn forward_char_mid_buffer_only_moves() {
    let mut z = with_ghost(git_history());
    z.send("\x02"); // ⌃B: cursor to 4
    z.send("\x1b[C");
    let s = z.wait_state(|s| s.cursor == 5);
    assert_eq!(s.buffer, "git p");
    assert_eq!(s.postdisplay, "ush origin main");
}

#[test]
fn end_key_accepts_when_free() {
    for seq in ["\x1b[F", "\x1b[4~"] {
        let mut z = with_ghost(git_history());
        z.send(seq);
        let s = z.wait_state(|s| s.buffer == "git push origin main");
        assert_fully_accepted(&s);
    }
}

#[test]
fn alt_right_accepts_a_word_when_free() {
    // Same `forward-word` semantics as above (zshzle). Ruling (controller, Task 7).
    let mut z = with_ghost(git_history());
    z.send("\x1b[1;3C");
    let s = z.wait_state(|s| s.buffer == "git push ");
    assert_eq!(s.postdisplay, "origin main");
}

#[test]
fn user_binding_of_end_is_kept() {
    let mut z = with_ghost(ZshOpts {
        rc_before: "bindkey '^[[F' beginning-of-line".into(),
        ..git_history()
    });
    z.send("\x1b[F");
    let s = z.wait_state(|s| s.cursor == 0);
    assert_eq!(s.buffer, "git p");
    assert_eq!(s.postdisplay, "ush origin main");
}

#[test]
fn user_binding_of_alt_right_is_kept() {
    let mut z = with_ghost(ZshOpts {
        rc_before: "bindkey '^[[1;3C' beginning-of-line".into(),
        ..git_history()
    });
    z.send("\x1b[1;3C");
    let s = z.wait_state(|s| s.cursor == 0);
    assert_eq!(s.buffer, "git p");
    assert_eq!(s.postdisplay, "ush origin main");
}

#[test]
fn accept_line_clears_ghost_text() {
    let mut z = with_ghost(git_history());
    let mark = z.screen_now().len();
    z.send("\r");
    std::thread::sleep(Duration::from_millis(300));
    // Only what the shell drew after Enter: the line is redrawn without the ghost text.
    let after = z.screen_now()[mark..].to_string();
    assert!(
        !printable(&after).contains("ush origin"),
        "ghost text stayed on the line: {after:?}"
    );
}

#[test]
fn up_arrow_clears_ghost_text() {
    let mut z = with_ghost(git_history());
    z.send("\x1b[A");
    let s = z.wait_state(|s| s.postdisplay.is_empty());
    assert!(s.region_highlight.is_empty(), "{s:?}");
}

#[test]
fn vi_end_of_line_accepts() {
    let mut z = with_ghost(vi_opts());
    to_vicmd(&mut z);
    z.send("$");
    let s = z.wait_state(|s| s.buffer == "git push origin main");
    assert_fully_accepted(&s);
    assert_eq!(s.cursor, 19, "vicmd cursor sits on the last character");
}

#[test]
fn vi_add_eol_accepts() {
    let mut z = with_ghost(vi_opts());
    to_vicmd(&mut z);
    z.send("A");
    let s = z.wait_state(|s| s.buffer == "git push origin main");
    assert_fully_accepted(&s);
    assert_eq!(s.cursor, 20);
}

#[test]
fn vi_forward_word_accepts_part() {
    let mut z = with_ghost(vi_opts());
    to_vicmd(&mut z);
    z.send("w");
    let s = z.wait_state(|s| s.buffer == "git push o");
    assert_eq!(s.postdisplay, "rigin main");
}

#[test]
fn tab_ctrl_r_ctrl_t_are_not_bound_by_us() {
    const DUMP: &str = "for k in '^I' '^R' '^T' '^[[A'; do bindkey -- $k; done";
    let mut z = ZshHarness::start(ZshOpts {
        // Before the plugin's first precmd: the bindings as zsh and the rc leave them.
        rc_after: format!("{DUMP} > \"$HOME/bind-before\""),
        ..git_history()
    });
    // After the first prompt the plugin has started and made its bindings.
    z.run(&format!("{DUMP} > \"$HOME/bind-after\""));
    let before = std::fs::read_to_string(z.home().join("bind-before")).unwrap();
    let after = std::fs::read_to_string(z.home().join("bind-after")).unwrap();
    assert!(before.contains("\"^I\""), "empty dump: {before:?}");
    assert_eq!(before, after);
}

// ---- Task 8: command reports (§5.8) and the history re-read ----
// Reports are one prompt late, so a test that expects a command to be suggested runs one more
// command (`run("true")`) after it.

/// Records the wire. It keeps a copy of its stdout (the answer pipe) open on fd 3: with stdout
/// redirected away the shell would see end-of-file on the answer pipe, take the core for dead
/// and stop, which is right for a dead core but not what these tests are about.
const RECORDER: &str = r#"exec 3>&1; exec cat > "$HOME/wire.log""#;

/// Types `typed`, waits for the ghost text to be `want`, lets any late report land, and checks
/// it is still `want` (a hidden line wrongly reported would replace it).
fn assert_suggestion_stays(z: &mut ZshHarness, typed: &str, want: &str) {
    z.send(typed);
    z.wait_state(|s| s.postdisplay == want);
    std::thread::sleep(Duration::from_millis(300));
    z.send("\x7f");
    z.send(&typed[typed.len() - 1..]);
    std::thread::sleep(Duration::from_millis(100));
    let s = z.wait_state(|s| s.postdisplay == want);
    assert_eq!(s.postdisplay, want, "{s:?}");
}

#[test]
fn command_run_in_session_is_suggested() {
    let mut z = ZshHarness::start(ZshOpts::default());
    z.run("echo one");
    z.run("true");
    z.send("echo o");
    z.wait_state(|s| s.postdisplay == "ne");
}

#[test]
fn report_waits_for_the_next_command() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(RECORDER),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("echo one");
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        !read_wire(&home).lines().any(|l| l.starts_with("ran")),
        "{:?}",
        read_wire(&home)
    );
    z.run("true");
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home).lines().any(
            |l| l.starts_with("ran") && l.ends_with(&format!("{US}echo one"))
        )),
        "wire: {:?}",
        read_wire(&home)
    );
    assert!(!read_wire(&home)
        .lines()
        .any(|l| l.starts_with("ran") && l.ends_with(&format!("{US}true"))));
}

#[test]
fn space_led_command_is_not_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt histignorespace".into(),
        ..Default::default()
    });
    z.run("echo shown");
    z.run(" echo secret");
    z.run("true");
    assert_suggestion_stays(&mut z, "echo s", "hown");
}

#[test]
fn history_ignore_match_is_not_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "HISTORY_IGNORE='echo secret*'".into(),
        ..Default::default()
    });
    z.run("echo shown");
    z.run("echo secret1");
    z.run("true");
    assert_suggestion_stays(&mut z, "echo s", "hown");
}

#[test]
fn line_rejected_by_another_zshaddhistory_hook_is_not_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "_t_rej() { [[ $1 != 'echo secret'* ]] }; add-zsh-hook zshaddhistory _t_rej"
            .into(),
        ..Default::default()
    });
    z.run("echo shown");
    z.run("echo secret1");
    z.run("true");
    assert_suggestion_stays(&mut z, "echo s", "hown");
}

#[test]
fn alias_with_leading_space_is_not_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt histignorespace".into(),
        rc_after: "alias sp=' echo hidden'".into(),
        ..Default::default()
    });
    z.run("sx=1");
    z.run("sp");
    z.run("true");
    assert_suggestion_stays(&mut z, "s", "x=1");
}

#[test]
fn repeated_hidden_line_is_not_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt histignorespace".into(),
        ..Default::default()
    });
    z.run("echo shown");
    z.run(" echo secret");
    z.run(" echo secret");
    z.run("true");
    assert_suggestion_stays(&mut z, "echo s", "hown");
}

#[test]
fn reports_exit_status_and_start_cwd() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(RECORDER),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("mkdir sub; cd sub");
    z.run("false");
    z.run("true");
    let want = format!("ran{US}{}/sub{US}1{US}", home.display());
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home).lines().any(
            |l| {
                l.strip_prefix(&want).is_some_and(|rest| {
                    rest.strip_suffix(&format!("{US}false"))
                        .is_some_and(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
                })
            }
        )),
        "wire: {:?}",
        read_wire(&home)
    );
}

#[test]
fn our_hook_never_rejects_a_line() {
    let mut z = ZshHarness::start(ZshOpts::default());
    z.run("echo kept");
    z.run("fc -ln -1 >| $HOME/fc");
    let got = std::fs::read_to_string(z.home().join("fc")).unwrap();
    assert_eq!(got.trim(), "echo kept");
}

#[test]
fn history_file_appended_by_another_shell_is_seen() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x15");
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(z.histfile())
        .unwrap();
    std::io::Write::write_all(&mut f, b"git commit -m wip\n").unwrap();
    drop(f);
    z.send("git c");
    z.wait_state(|s| s.postdisplay == "ommit -m wip");
}

#[test]
fn history_file_rewritten_without_a_line_drops_it() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["rm build.log", "ls"],
        ..Default::default()
    });
    z.send("rm");
    z.wait_state(|s| s.postdisplay == " build.log");
    z.send("\x15");
    let tmp = z.home().join("hist.tmp");
    std::fs::write(&tmp, "ls\n").unwrap();
    std::fs::rename(&tmp, z.histfile()).unwrap();
    z.send("rm");
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        // Each retype is a fresh request.
        let s = z.state();
        if s.postdisplay.is_empty() && s.buffer == "rm" {
            break;
        }
        assert!(Instant::now() < end, "still suggested: {s:?}");
        std::thread::sleep(Duration::from_millis(100));
        z.send("\x7f");
        z.send("m");
    }
}

#[test]
fn no_histfile_session_commands_still_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "unset HISTFILE".into(),
        ..Default::default()
    });
    z.run("echo hi");
    z.run("true");
    z.send("echo h");
    z.wait_state(|s| s.postdisplay == "i");
}

#[test]
fn history_ignore_is_matched_under_kshglob() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt kshglob; HISTORY_IGNORE='@(echo secret)*'".into(),
        ..Default::default()
    });
    z.run("echo shown");
    z.run("echo secret1");
    z.run("true");
    assert_suggestion_stays(&mut z, "echo s", "hown");
}

#[test]
fn plugin_loads_without_parse_error_under_shglob() {
    // Ghost text only appears if `_fuxx_as_precmd` was defined and started the core. (zsh's own
    // add-zle-hook-widget dispatcher prints "No such widget" on every prompt under SH_GLOB, which
    // is zsh's, not ours; so this test types no command and looks only for the parse error.)
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt shglob".into(),
        ..git_history()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    let screen = printable(&z.screen_now()).to_lowercase();
    assert!(!screen.contains("parse error"), "screen: {screen:?}");
}

#[test]
fn invalid_history_ignore_prints_nothing_and_reports_nothing() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "HISTORY_IGNORE='('".into(),
        core_script: Some(RECORDER),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("echo one");
    z.run("true");
    z.run("true");
    std::thread::sleep(Duration::from_millis(300));
    let screen = printable(&z.screen_now()).to_lowercase();
    assert!(!screen.contains("bad pattern"), "screen: {screen:?}");
    assert!(
        !read_wire(&home).lines().any(|l| l.starts_with("ran")),
        "wire: {:?}",
        read_wire(&home)
    );
}

// ---- Final review fixes ----

/// A stub core that says `ready` and then never reads another byte.
const READY_THEN_DEAF: &str = r#"IFS= read -r hello; printf 'ready\0371\n'
exec sleep 1000"#;

#[test]
fn widget_redefined_after_the_first_prompt_is_wrapped() {
    // oh-my-zsh style: the widget is (re)made by a command at a later prompt, not by the rc.
    let mut z = ZshHarness::start(git_history());
    z.run(
        "autoload -U up-line-or-beginning-search; zle -N up-line-or-beginning-search; \
         bindkey '^[[A' up-line-or-beginning-search",
    );
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x1b[A"); // ↑: history beginning search, buffer becomes the whole entry
    let s = z.wait_state(|s| s.buffer == "git push origin main");
    assert_eq!(s.postdisplay, "", "stale ghost text: {s:?}");
    assert!(
        s.region_highlight.is_empty(),
        "stale highlight entry: {s:?}"
    );
}

#[test]
fn widget_made_after_the_first_prompt_gets_wrapped_once() {
    let mut z = ZshHarness::start(git_history());
    z.run("my-w() { zle backward-delete-char }; zle -N my-w");
    z.run("source ~/.zshrc"); // re-sourcing must not wrap again
    z.run("print -r -- $widgets[my-w] $widgets[fuxx-as-orig-1-my-w] ${+widgets[fuxx-as-orig-2-my-w]} $widgets[fuxx-as-orig-1-forward-char] ${+widgets[fuxx-as-orig-2-forward-char]} $widgets[fuxx-as-orig-1-up-line-or-history] >| $HOME/w");
    let w = std::fs::read_to_string(z.home().join("w")).unwrap();
    assert_eq!(
        w.trim(),
        "user:_fuxx_as_bound_1_my-w user:my-w 0 builtin 0 builtin",
        "widgets: {w:?}"
    );
}

#[test]
fn a_core_that_stops_reading_never_freezes_the_shell() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(READY_THEN_DEAF),
        ..Default::default()
    });
    let pid = z.state().core_pid.expect("core pid");
    // 40 commands of ~300 characters is far more than a FIFO holds (8 KiB on macOS); each `run`
    // asserts its prompt comes back within 10 s.
    for i in 0..40 {
        z.run(&format!(": {i} {}", "x".repeat(300)));
    }
    let s = z.wait_state(|s| s.core_pid.is_none());
    assert_eq!(s.buffer, "");
    assert!(
        poll(Duration::from_secs(2), || !alive(pid)),
        "stub core {pid} still running"
    );
    let screen = printable(&z.screen_now()).to_lowercase();
    for bad in ["fuxx", "error", "broken pipe", "bad file", "failed"] {
        assert!(!screen.contains(bad), "{bad:?} on screen: {screen:?}");
    }
}

#[test]
fn a_failed_send_of_a_ran_report_stops_the_core() {
    // The next `ran` can't be written: the adapter ends off and kills the core (rule 6).
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(READY_THEN_DEAF),
        ..Default::default()
    });
    let pid = z.state().core_pid.expect("core pid");
    z.run("functions -c _fuxx_as_send _t_send; _fuxx_as_send() { [[ $1 == ran ]] && return 1; _t_send \"$@\" }");
    z.run("echo one");
    z.run("echo two");
    let s = z.wait_state(|s| s.core_pid.is_none());
    assert_eq!(s.buffer, "");
    assert!(
        poll(Duration::from_secs(2), || !alive(pid)),
        "stub core {pid} still running"
    );
}

#[test]
fn the_core_starts_in_the_root_folder_and_not_niced() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(
            r#"pwd > "$HOME/core.cwd"; ps -o ni= -p $$ > "$HOME/core.ni"; exec cat > /dev/null"#,
        ),
        ..Default::default()
    });
    let cwd = z.home().join("core.cwd");
    let ni = z.home().join("core.ni");
    assert!(poll(Duration::from_secs(3), || {
        std::fs::read_to_string(&ni).is_ok_and(|t| !t.trim().is_empty())
    }));
    assert_eq!(std::fs::read_to_string(&cwd).unwrap().trim(), "/");
    // Same niceness as the shell itself (whatever the test runner has), not BG_NICE's extra 5.
    z.run("ps -o ni= -p $$ >| $HOME/shell.ni");
    let shell_ni = std::fs::read_to_string(z.home().join("shell.ni")).unwrap();
    assert_eq!(
        std::fs::read_to_string(&ni).unwrap().trim(),
        shell_ni.trim()
    );
}

#[test]
fn the_spare_response_reader_stays_until_ready_arrives() {
    // No `ready` ever: the spare reader on `resp` must still be open (it keeps the shell from
    // seeing EOF before the core has opened its end).
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"exec cat > /dev/null"#),
        ..Default::default()
    });
    z.run("print -r -- $_FUXX_AS_SPARE_FD >| $HOME/spare; { : >&$_FUXX_AS_SPARE_FD } 2>/dev/null && print open >| $HOME/spare_open");
    let spare = std::fs::read_to_string(z.home().join("spare")).unwrap();
    assert!(!spare.trim().is_empty(), "no spare descriptor kept");
    assert!(z.home().join("spare_open").exists(), "spare fd not open");
}

#[test]
fn the_spare_response_reader_is_closed_once_ready_arrives() {
    let mut z = ZshHarness::start(git_history());
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main"); // the handler ran, so `ready` was read
    z.send("\x15");
    z.run("print -r -- \"[$_FUXX_AS_SPARE_FD]\" >| $HOME/spare");
    let spare = std::fs::read_to_string(z.home().join("spare")).unwrap();
    assert_eq!(spare.trim(), "[]");
}

// ---- Another plugin that wraps widgets, zsh-syntax-highlighting style ----

/// `fakehl_load` wraps a few widgets the way zsh-syntax-highlighting does: a fresh `orig-…` name
/// per load, a `user:` widget copied by its function, a builtin called as `.name`, a widget that
/// is already its own left alone. Its wrapper appends `x` to `$HOME/hl-marker` and calls the saved
/// widget, so the test can see it still runs.
const FAKE_HL: &str = r#"
fakehl_load() {
  local w prefix=orig-fakehl$(( ++_FAKEHL_GEN ))
  for w in self-insert forward-char end-of-line backward-delete-char accept-line \
           forward-word emacs-forward-word vi-forward-word; do
    case ${widgets[$w]-} in
      user:_fakehl_widget_*) continue ;;
      user:*)
        zle -N $prefix-$w ${widgets[$w]#*:}
        functions[_fakehl_widget_$prefix-$w]="_fakehl_call $prefix-$w -- \"\$@\"" ;;
      builtin)
        functions[_fakehl_widget_$prefix-$w]="_fakehl_call .$w -- \"\$@\"" ;;
      *) continue ;;
    esac
    zle -N $w _fakehl_widget_$prefix-$w
  done
}
_fakehl_call() { print -rn -- x >> $HOME/hl-marker; builtin zle "$@" }
"#;

/// Several prompts and keys after the other plugin has wrapped us: no recursion, ghost text,
/// accept, Enter, and the other plugin's wrapper still runs.
fn assert_works_with_fake_hl(z: &mut ZshHarness) {
    z.run("true");
    z.run("true");
    let _ = std::fs::remove_file(z.home().join("hl-marker"));
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x1b[C"); // → accepts
    let s = z.wait_state(|s| s.buffer == "git push origin main");
    assert_eq!(s.postdisplay, "", "{s:?}");
    z.send("\x15");
    z.wait_state(|s| s.buffer.is_empty());
    z.run("print -r -- done-$(( 40 + 2 ))");
    let screen = printable(&z.screen_now());
    assert!(screen.contains("done-42"), "Enter didn't run: {screen:?}");
    let lower = screen.to_lowercase();
    for bad in ["nested", "error", "not found"] {
        assert!(!lower.contains(bad), "{bad:?} on screen: {screen:?}");
    }
    let marker = std::fs::read_to_string(z.home().join("hl-marker")).unwrap_or_default();
    assert!(
        marker.len() >= 5,
        "other plugin's wrapper didn't run: {marker:?}"
    );
}

#[test]
fn a_plugin_that_wraps_us_after_the_first_prompt_does_not_recurse() {
    // zinit turbo / zsh-defer style: loaded at a later prompt, after our first wrap.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: FAKE_HL.into(),
        ..git_history()
    });
    z.run("fakehl_load");
    assert_works_with_fake_hl(&mut z);
}

#[test]
fn a_plugin_that_wraps_us_survives_sourcing_zshrc_again() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: format!("{FAKE_HL}\nfakehl_load"),
        ..git_history()
    });
    z.run("source ~/.zshrc");
    assert_works_with_fake_hl(&mut z);
    z.run("source ~/.zshrc");
    assert_works_with_fake_hl(&mut z);
}

#[test]
fn a_plugin_that_wraps_widgets_before_us_still_works() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: format!("{FAKE_HL}\nfakehl_load"),
        ..git_history()
    });
    assert_works_with_fake_hl(&mut z);
}

/// zsh-autosuggestions style: at every precmd it wraps again every widget whose definition isn't
/// its own (ours included), each time under a fresh `fakeas-orig-N-<w>` named in its function.
const FAKE_AS: &str = r#"
typeset -gA _FAKEAS_N
_fakeas_wrap_all() {
  local w n
  for w in ${(k)widgets}; do
    case $w in (.*|_*|fakeas-*|zle-*|orig-*) continue ;; esac
    case ${widgets[$w]} in
      user:_fakeas_bound_*) continue ;;
      user:*|builtin) ;;
      *) continue ;;
    esac
    n=$(( ${_FAKEAS_N[$w]-0} + 1 ))
    if [[ ${widgets[$w]} == builtin ]]; then
      zle -A $w fakeas-orig-$n-$w || continue
    else
      zle -N fakeas-orig-$n-$w ${widgets[$w]#*:} || continue
    fi
    _FAKEAS_N[$w]=$n
    functions[_fakeas_bound_${n}_$w]="_fakeas_call fakeas-orig-$n-${(q)w} \"\$@\""
    zle -N $w _fakeas_bound_${n}_$w
  done
}
_fakeas_call() { local o=$1; shift; builtin zle $o -- "$@" }
autoload -Uz add-zsh-hook
add-zsh-hook precmd _fakeas_wrap_all
"#;

/// The same, but its function names the saved widget only through a variable, so we can't see
/// that it calls us.
const FAKE_VAR: &str = r#"
typeset -gA _FAKEVAR_N
_fakevar_wrap_all() {
  local w n v
  for w in self-insert forward-char backward-delete-char; do
    [[ ${widgets[$w]} == user:_fakevar_bound_* ]] && continue
    n=$(( ${_FAKEVAR_N[$w]-0} + 1 ))
    _FAKEVAR_N[$w]=$n
    zle -A $w fakevar-orig-$n-$w || continue
    v=_FAKEVAR_ORIG_${n}_${w//-/_}
    typeset -g $v=fakevar-orig-$n-$w
    functions[_fakevar_bound_${n}_$w]="_fakevar_call $v \"\$@\""
    zle -N $w _fakevar_bound_${n}_$w
  done
}
_fakevar_call() { local o=${(P)1}; shift; builtin zle $o -- "$@" }
autoload -Uz add-zsh-hook
add-zsh-hook precmd _fakevar_wrap_all
"#;

/// `n` empty prompts.
fn prompts(z: &mut ZshHarness, n: usize) {
    for _ in 0..n {
        z.run("");
    }
}

/// `$_FUXX_AS_WRAPS[w]` for each `w`, space-separated.
fn our_generations(z: &mut ZshHarness, ws: &str) -> Vec<u32> {
    z.run(&format!(
        "for w in {ws}; do print -rn -- \"${{_FUXX_AS_WRAPS[$w]-0}} \"; done >| $HOME/gens"
    ));
    let screen = printable(&z.screen_now());
    std::fs::read_to_string(z.home().join("gens"))
        .unwrap_or_else(|_| {
            let tail: String = screen
                .chars()
                .rev()
                .take(400)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            panic!("no gens; screen ends: {tail:?}")
        })
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect()
}

fn widget_count(z: &mut ZshHarness) -> usize {
    z.run("print -r -- ${#widgets} >| $HOME/count");
    std::fs::read_to_string(z.home().join("count"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn assert_no_errors_on_screen(z: &mut ZshHarness) {
    let screen = printable(&z.screen_now());
    let lower = screen.to_lowercase();
    for bad in ["nested", "error", "not found", "no such"] {
        assert!(!lower.contains(bad), "{bad:?} on screen: {screen:?}");
    }
}

#[test]
fn a_plugin_that_rewraps_at_every_prompt_does_not_grow_the_chain() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: FAKE_AS.into(),
        ..git_history()
    });
    prompts(&mut z, 5);
    let early = widget_count(&mut z);
    prompts(&mut z, 300);
    assert_eq!(widget_count(&mut z), early, "widgets keep being made");
    let gens = our_generations(&mut z, "self-insert forward-char accept-line");
    assert!(gens.iter().all(|&n| n <= 2), "our generations: {gens:?}");
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x1b[C");
    z.wait_state(|s| s.buffer == "git push origin main" && s.postdisplay.is_empty());
    assert_no_errors_on_screen(&mut z);
}

#[test]
fn a_plugin_we_cannot_see_through_is_wrapped_a_bounded_number_of_times() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: FAKE_VAR.into(),
        ..git_history()
    });
    prompts(&mut z, 300);
    let gens = our_generations(&mut z, "self-insert forward-char backward-delete-char");
    assert!(gens.iter().all(|&n| n <= 20), "our generations: {gens:?}");
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x1b[C");
    z.wait_state(|s| s.buffer == "git push origin main" && s.postdisplay.is_empty());
    assert_no_errors_on_screen(&mut z);
}

/// The real core behind a `tee` that records every request into `$HOME/wire.log`.
fn teed_core() -> &'static str {
    Box::leak(
        format!(
            r#"tee "$HOME/wire.log" | exec '{}' "$@""#,
            env!("CARGO_BIN_EXE_fuxx-completes")
        )
        .into_boxed_str(),
    )
}

fn suggests(z: &ZshHarness) -> usize {
    read_wire(z.home())
        .lines()
        .filter(|l| l.starts_with(&format!("suggest{US}")))
        .count()
}

/// The fake highlighter (it wraps forward-word too) loaded at a prompt, after our first wrap,
/// on the real core behind a tee.
fn under_fake_hl() -> ZshHarness {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: FAKE_HL.into(),
        core_script: Some(teed_core()),
        ..git_history()
    });
    z.run("fakehl_load");
    z.run("true");
    z
}

fn assert_one_entry_of_ours(s: &common::LineState) {
    assert_eq!(s.region_highlight.len(), 1, "{s:?}");
}

#[test]
fn partial_accept_of_the_last_word_under_another_plugin() {
    for key in ["\x1bf", "\x1b[1;3C"] {
        let mut z = under_fake_hl();
        z.send("git push origin m");
        z.wait_state(|s| s.postdisplay == "ain");
        z.send(key);
        let s = z.wait_state(|s| s.buffer != "git push origin m");
        assert_eq!(s.buffer, "git push origin main", "key {key:?}: {s:?}");
        assert_eq!(s.postdisplay, "", "key {key:?}: {s:?}");
        assert!(s.region_highlight.is_empty(), "key {key:?}: {s:?}");
        assert_no_errors_on_screen(&mut z);
    }
}

#[test]
fn partial_accept_of_one_word_under_another_plugin() {
    for (keys, key) in [
        ("git p", "\x1bf"),
        ("git p", "\x1b[1;3C"),
        ("git p\x02", "\x1bf"),
    ] {
        let mut z = under_fake_hl();
        z.send(keys);
        z.wait_state(|s| s.postdisplay == "ush origin main");
        z.send(key);
        let s = z.wait_state(|s| s.buffer != "git p");
        assert_eq!(s.buffer, "git push ", "{keys:?} {key:?}: {s:?}");
        assert_eq!(s.postdisplay, "origin main", "{keys:?} {key:?}: {s:?}");
        assert_one_entry_of_ours(&s);
        // Typing on still works and leaves one entry of ours.
        z.send("o");
        let s = z.wait_state(|s| s.buffer == "git push o" && s.postdisplay == "rigin main");
        assert_one_entry_of_ours(&s);
        assert_no_errors_on_screen(&mut z);
    }
}

#[test]
fn one_request_per_key_under_another_plugin() {
    let mut z = under_fake_hl();
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    std::thread::sleep(Duration::from_millis(300));
    let before = suggests(&z);
    z.send("u");
    z.wait_state(|s| s.buffer == "git pu" && s.postdisplay == "sh origin main");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(suggests(&z), before + 1, "wire: {:?}", read_wire(z.home()));
    z.send("\x1b[C"); // a full accept asks nothing
    z.wait_state(|s| s.buffer == "git push origin main");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(suggests(&z), before + 1, "wire: {:?}", read_wire(z.home()));
}

#[test]
fn a_user_widget_calling_an_accept_widget_still_accepts() {
    let mut z = with_ghost(ZshOpts {
        rc_after: "my-end() { zle end-of-line }; zle -N my-end; bindkey '^Xe' my-end\n\
                   my-fw() { zle forward-word }; zle -N my-fw; bindkey '^Xf' my-fw"
            .into(),
        ..git_history()
    });
    z.send("\x18e");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_fully_accepted(&s);
    z.send("\x15");
    z.wait_state(|s| s.buffer.is_empty());
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x18f");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_eq!(s.buffer, "git push ", "{s:?}");
    assert_eq!(s.postdisplay, "origin main", "{s:?}");
}

#[test]
fn sourcing_an_rc_that_redefines_widgets_many_times_keeps_suggestions() {
    // oh-my-zsh's lib/misc.zsh and key-bindings.zsh do this on every source.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "autoload -Uz url-quote-magic; zle -N self-insert url-quote-magic\n\
                   autoload -U up-line-or-beginning-search; zle -N up-line-or-beginning-search\n\
                   bindkey '^[[A' up-line-or-beginning-search"
            .into(),
        ..git_history()
    });
    for _ in 0..25 {
        z.run("source ~/.zshrc");
    }
    let gens = our_generations(&mut z, "self-insert up-line-or-beginning-search");
    assert!(gens.iter().all(|&n| n <= 3), "our generations: {gens:?}");
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x1b[C");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_fully_accepted(&s);
    assert_no_errors_on_screen(&mut z);
}

#[test]
fn a_widget_function_redefined_to_stop_calling_us_is_wrapped_again() {
    let mut z = ZshHarness::start(git_history());
    z.run("zle -A self-insert saved-si; my-si() { zle saved-si }; zle -N self-insert my-si");
    z.run("true");
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x15");
    z.wait_state(|s| s.buffer.is_empty());
    z.run("my-si() { zle .self-insert }");
    z.run("true");
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main");
    assert_eq!(s.buffer, "git p");
}

#[test]
fn an_rc_with_a_fresh_name_highlighter_sourced_many_times_keeps_suggestions() {
    // oh-my-zsh sets self-insert back to url-quote-magic on every source, then a highlighter
    // wraps it under a fresh name: each source shows us a definition we never saw before.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: format!(
            "autoload -Uz url-quote-magic; zle -N self-insert url-quote-magic\n{FAKE_HL}\nfakehl_load"
        ),
        ..git_history()
    });
    for _ in 0..25 {
        z.run("source ~/.zshrc");
    }
    assert_works_with_fake_hl(&mut z);
    assert_no_errors_on_screen(&mut z);
}

#[test]
fn a_partial_widget_whose_original_calls_another_partial_widget_appends_once() {
    let rc = "my-fw() { zle emacs-forward-word }; zle -N forward-word my-fw";
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: rc.into(),
        ..git_history()
    });
    z.send("git push origin m");
    z.wait_state(|s| s.postdisplay == "ain");
    z.send("\x1bf");
    let s = z.wait_state(|s| s.buffer != "git push origin m");
    assert_fully_accepted(&s);
    z.send("\x15");
    z.wait_state(|s| s.buffer.is_empty());
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x1bf");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_eq!(s.buffer, "git push", "{s:?}");
    assert_eq!(s.postdisplay, " origin main", "{s:?}");
    assert_one_entry_of_ours(&s);
}

#[test]
fn a_builtin_widget_aliased_to_another_builtin_keeps_the_new_behaviour() {
    let mut z = ZshHarness::start(git_history());
    z.run("zle -A .end-of-line forward-char");
    z.run("true");
    z.send("git pu");
    z.wait_state(|s| s.postdisplay == "sh origin main");
    z.send("\x01"); // ⌃A: cursor to 0
    z.wait_state(|s| s.cursor == 0);
    z.send("\x1b[C"); // forward-char, now end-of-line: mid-buffer it only moves
    let s = z.wait_state(|s| s.cursor != 0);
    assert_eq!(s.cursor, 6, "{s:?}");
    assert_eq!(s.buffer, "git pu", "{s:?}");
    assert_eq!(s.postdisplay, "sh origin main", "{s:?}");
}

// ---- Tab and Esc (design §6, the user's decision 2026-11-13) ----
// Tab accepts the ghost text while it shows (cursor at the end); otherwise the widget bound to Tab
// runs as before, and the ghost text stays off until the next edit. Esc clears a completion list
// and hides the ghost text; in emacs mode it is bound only when `^[` is free, in vi mode the
// `vi-cmd-mode` that Esc runs does the same on its way.

/// Three folders starting with "alpha" and one "beta", in the shell's (temporary) home.
/// The folders the `cd` histories below go to exist, or the core passes those entries over
/// (design §5.4).
const DIRS: &str = "command mkdir -p alpha1/x alpha2/deep alpha3 beta";
const COMPINIT: &str = "autoload -Uz compinit; compinit -u -d $HOME/.zcompdump";
/// A Tab widget that only marks the buffer, standing in for fzf's or fzf-tab's.
fn tab_widget(name: &str) -> String {
    format!("{name}() {{ BUFFER+=T; CURSOR=$#BUFFER }}\nzle -N {name}\nbindkey '^I' {name}")
}

/// The output since byte `mark`, once the shell has had `ms` to draw.
fn output_after(z: &mut ZshHarness, mark: usize, ms: u64) -> String {
    std::thread::sleep(Duration::from_millis(ms));
    z.screen_now()[mark..].to_string()
}

#[test]
fn tab_with_ghost_accepts_the_whole_suggestion_and_lists_nothing() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        rc_after: COMPINIT.into(),
        history: vec!["cd alpha2/deep"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "cd al", "pha2/deep");
    let mark = z.screen_now().len();
    z.send("\t");
    let s = z.wait_state(|s| s.buffer == "cd alpha2/deep");
    assert_eq!(s.cursor, 14, "{s:?}");
    assert_eq!(s.postdisplay, "", "{s:?}");
    assert!(s.region_highlight.is_empty(), "{s:?}");
    let after = output_after(&mut z, mark, 200);
    assert!(
        !after.contains("alpha1") && !after.contains('\x07'),
        "a completion ran: {after:?}"
    );
}

#[test]
fn tab_without_ghost_still_completes() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        rc_after: COMPINIT.into(),
        ..Default::default()
    });
    z.send("cd be\t");
    z.wait_state(|s| s.buffer == "cd beta/");
    z.send("\x15cd al\t");
    z.wait_state(|s| s.buffer == "cd alpha");
    let mark = z.screen_now().len();
    z.send("\t");
    let after = output_after(&mut z, mark, 1500);
    assert!(printable(&after).contains("alpha3/"), "no list: {after:?}");
    let s = z.state();
    assert_eq!(s.buffer, "cd alpha", "{s:?}");
}

#[test]
fn tab_bound_to_another_plugins_widget_still_runs_it_when_no_ghost() {
    for name in ["fzf-completion", "fzf-tab-complete"] {
        let mut z = ZshHarness::start(ZshOpts {
            rc_after: tab_widget(name),
            ..git_history()
        });
        z.send("zz\t");
        let s = z.wait_state(|s| s.buffer == "zzT");
        assert_eq!(s.postdisplay, "", "{name}: {s:?}");
        z.send("\x15git p");
        z.wait_state(|s| s.postdisplay == "ush origin main");
        z.send("\t");
        let s = z.wait_state(|s| s.buffer != "git p");
        assert_fully_accepted(&s);
    }
}

#[test]
fn tab_mid_buffer_runs_the_tab_widget() {
    let mut z = with_ghost(ZshOpts {
        rc_after: tab_widget("my-tab"),
        ..git_history()
    });
    z.send("\x02"); // ⌃B
    z.wait_state(|s| s.cursor == 4);
    z.send("\t");
    let s = z.wait_state(|s| s.buffer == "git pT");
    assert_eq!(s.postdisplay, "", "{s:?}");
    assert!(s.region_highlight.is_empty(), "{s:?}");
}

#[test]
fn tab_right_after_an_accept_runs_the_tab_widget() {
    let mut z = with_ghost(ZshOpts {
        rc_after: tab_widget("my-tab"),
        ..git_history()
    });
    z.send("\x1b[C");
    z.wait_state(|s| s.buffer == "git push origin main");
    z.send("\t");
    z.wait_state(|s| s.buffer == "git push origin mainT");
}

#[test]
fn tab_with_a_request_in_flight_completes_and_the_late_answer_is_dropped() {
    // The stub answers every request 0.6 s late with the same suggestion.
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: tab_widget("my-tab"),
        core_script: Some(
            r#"US=$(printf '\037')
IFS= read -r hello; printf 'ready%s1\n' "$US"
while IFS=$US read -r kind id rest; do
  [ "$kind" = suggest ] || continue
  sleep 0.6; printf 'suggestion%s%s%sSUGG\n' "$US" "$id" "$US"
done"#,
        ),
        ..Default::default()
    });
    z.send("ab\t");
    z.wait_state(|s| s.buffer == "abT");
    std::thread::sleep(Duration::from_millis(1800));
    let s = z.state();
    assert_eq!(s.buffer, "abT", "{s:?}");
    assert_eq!(s.postdisplay, "", "late answer drawn after Tab: {s:?}");
}

/// "cd al" with a ghost, Esc to hide it, then Tab four times: the prefix, the list, then the menu
/// takes the first and the second folder. A ghost coming back would make a Tab accept it instead.
fn tab_tab_tab(rc: &str) -> (ZshHarness, String) {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        rc_after: format!("{COMPINIT}\n{rc}"),
        history: vec!["cd alpha2/deep"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "cd al", "pha2/deep");
    esc(&mut z);
    z.wait_state(|s| s.postdisplay.is_empty());
    let mark = z.screen_now().len();
    // No state() between the Tabs: the dump widget would end the completion sequence.
    for _ in 0..4 {
        z.send("\t");
        std::thread::sleep(Duration::from_millis(400));
        z.screen_now(); // read the output, or a full pty stalls the shell's next draw
    }
    let after = z.screen_now()[mark..].to_string();
    (z, after)
}

#[test]
fn tab_after_a_list_keeps_completing_with_auto_menu() {
    let (mut z, after) = tab_tab_tab("");
    assert!(printable(&after).contains("alpha3/"), "no list: {after:?}");
    let s = z.state();
    assert_eq!(s.buffer, "cd alpha2/", "{s:?}");
    assert_eq!(s.postdisplay, "", "{s:?}");
}

#[test]
fn tab_after_a_list_keeps_completing_with_menu_select() {
    let (mut z, after) = tab_tab_tab("zmodload zsh/complist; zstyle ':completion:*' menu select");
    assert!(
        after.contains("\x1b[7malpha2/"),
        "menu not on alpha2: {after:?}"
    );
    z.send("\r"); // in the menu: take the match, the line stays
    let s = z.wait_state(|s| s.buffer == "cd alpha2/");
    assert_eq!(s.postdisplay, "", "{s:?}");
}

#[test]
fn tab_inserts_the_suggestion_literally() {
    let entries = [
        r#"echo "a  b" '$HOME' $PATH *.rs ~/x ü日本 {a,b} % `date`"#,
        // near the 1000-character cap
        Box::leak(format!("echo {}", "x".repeat(990)).into_boxed_str()),
    ];
    for entry in entries {
        let mut z = ZshHarness::start(ZshOpts {
            history: vec![entry],
            ..Default::default()
        });
        type_until_ghost(&mut z, "echo ", &entry[5..]);
        z.send("\t");
        let s = z.wait_state(|s| s.buffer == entry);
        assert_eq!(s.cursor, entry.chars().count(), "{s:?}");
        assert_eq!(s.postdisplay, "", "{s:?}");
    }
}

#[test]
fn tab_accepts_in_a_multiline_buffer() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["for i in 1 2\ndo\n  echo $i\ndone"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "for i in 1 2", "\ndo\n  echo $i\ndone");
    z.send("\x1b\r"); // a newline in the buffer
    z.wait_state(|s| s.postdisplay == "do\n  echo $i\ndone");
    z.send("\t");
    let s = z.wait_state(|s| s.buffer == "for i in 1 2\ndo\n  echo $i\ndone");
    assert_eq!(s.postdisplay, "", "{s:?}");
}

#[test]
fn tab_rebound_after_the_first_prompt_is_wrapped_once() {
    let mut z = ZshHarness::start(git_history());
    z.run(&tab_widget("my-tab").replace('\n', "; "));
    prompts(&mut z, 3);
    assert_eq!(our_generations(&mut z, "my-tab"), vec![1]);
    z.send("zz\t");
    z.wait_state(|s| s.buffer == "zzT");
    z.send("\x15git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\t");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_fully_accepted(&s);
}

#[test]
fn tab_left_unbound_stays_unbound() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "bindkey -r '^I'".into(),
        ..git_history()
    });
    z.run("bindkey '^I' >| $HOME/tab");
    let tab = std::fs::read_to_string(z.home().join("tab")).unwrap();
    assert_eq!(tab.trim(), "\"^I\" undefined-key");
}

#[test]
fn esc_hides_the_ghost_until_the_next_edit() {
    let mut z = with_ghost(git_history());
    esc(&mut z);
    let s = z.wait_state(|s| s.postdisplay.is_empty());
    assert_eq!(s.buffer, "git p", "{s:?}");
    assert_eq!(s.cursor, 5, "{s:?}");
    assert!(s.region_highlight.is_empty(), "{s:?}");
    z.send("\x01\x05"); // ⌃A ⌃E: moves are not edits
    std::thread::sleep(Duration::from_millis(400));
    let s = z.state();
    assert_eq!((s.cursor, s.postdisplay.as_str()), (5, ""), "{s:?}");
    z.send("u");
    let s = z.wait_state(|s| s.postdisplay == "sh origin main");
    assert_eq!(s.region_highlight, vec![our_entry(6, 20)], "{s:?}");
}

#[test]
fn esc_with_a_request_in_flight_drops_its_answer() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(
            r#"US=$(printf '\037')
IFS= read -r hello; printf 'ready%s1\n' "$US"
while IFS=$US read -r kind id rest; do
  [ "$kind" = suggest ] || continue
  sleep 0.6; printf 'suggestion%s%s%sSUGG\n' "$US" "$id" "$US"
done"#,
        ),
        ..Default::default()
    });
    z.send("ab");
    esc(&mut z);
    std::thread::sleep(Duration::from_millis(1200));
    let s = z.state();
    assert_eq!(
        (s.buffer.as_str(), s.postdisplay.as_str()),
        ("ab", ""),
        "{s:?}"
    );
}

#[test]
fn esc_clears_a_completion_list() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        ..Default::default()
    });
    z.send("cd al\t");
    z.wait_state(|s| s.buffer == "cd alpha");
    let mark = z.screen_now().len();
    z.send("\t");
    assert!(printable(&output_after(&mut z, mark, 400)).contains("alpha3/"));
    let mark = z.screen_now().len();
    z.send("\x1b");
    let after = output_after(&mut z, mark, 300);
    // No screen emulator here: the evidence is zsh's own "erase below" after the prompt line.
    assert!(after.contains("\x1b[J"), "list not erased: {after:?}");
    assert_eq!(printable(&after).trim(), "", "{after:?}");
    let s = z.state();
    assert_eq!(s.buffer, "cd alpha", "{s:?}");
}

/// "cd al" with the ghost text "pha2/deep", Esc, Tab (the prefix "cd alpha"), Tab (the list), then
/// "2": the list stays on screen and the ghost text "/deep" comes back for "cd alpha2".
fn list_and_ghost() -> ZshHarness {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        history: vec!["cd alpha2/deep"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "cd al", "pha2/deep");
    esc(&mut z);
    let mark = z.screen_now().len();
    z.send("\t");
    std::thread::sleep(Duration::from_millis(300));
    z.send("\t");
    std::thread::sleep(Duration::from_millis(300));
    assert!(printable(&z.screen_now()[mark..]).contains("alpha3/"));
    z.send("2");
    z.wait_state(|s| s.buffer == "cd alpha2" && s.postdisplay == "/deep");
    z
}

#[test]
fn esc_with_a_list_and_a_ghost_clears_both() {
    let mut z = list_and_ghost();
    let mark = z.screen_now().len();
    esc(&mut z);
    let after = output_after(&mut z, mark, 150);
    assert!(after.contains("\x1b[J"), "list not erased: {after:?}");
    let s = z.wait_state(|s| s.postdisplay.is_empty());
    assert!(s.region_highlight.is_empty(), "{s:?}");
    assert_eq!(s.buffer, "cd alpha2", "{s:?}");
}

#[test]
fn tab_accepting_with_a_list_on_screen_clears_the_list() {
    let mut z = list_and_ghost();
    let mark = z.screen_now().len();
    z.send("\t");
    let s = z.wait_state(|s| s.buffer == "cd alpha2/deep");
    assert_eq!(s.postdisplay, "", "{s:?}");
    let after = z.screen_now()[mark..].to_string();
    assert!(after.contains("\x1b[J"), "list not erased: {after:?}");
}

#[test]
fn esc_with_nothing_showing_changes_nothing_and_never_beeps() {
    let mut z = ZshHarness::start(git_history());
    z.send("zz");
    z.wait_state(|s| s.buffer == "zz");
    let mark = z.screen_now().len();
    esc(&mut z);
    esc(&mut z);
    z.send("\x1b\x1b"); // twice within KEYTIMEOUT
    std::thread::sleep(Duration::from_millis(150));
    let s = z.state();
    assert_eq!((s.buffer.as_str(), s.cursor), ("zz", 2), "{s:?}");
    let after = z.screen_now()[mark..].to_string();
    assert!(!after.contains('\x07'), "beep: {after:?}");
    assert_eq!(printable(&after).trim(), "", "{after:?}");
}

#[test]
fn a_user_binding_of_esc_is_kept() {
    let mut z = with_ghost(ZshOpts {
        rc_before: "bindkey '^[' beginning-of-line\n\
                    ee() { BUFFER=EE }; zle -N ee; bindkey '^[^[' ee"
            .into(),
        ..git_history()
    });
    esc(&mut z);
    let s = z.wait_state(|s| s.cursor == 0);
    assert_eq!(s.postdisplay, "ush origin main", "{s:?}");
    z.send("\x1b\x1b");
    z.wait_state(|s| s.buffer == "EE");
    z.send("\x15");
    z.run("bindkey '^[' >| $HOME/esc");
    let esc = std::fs::read_to_string(z.home().join("esc")).unwrap();
    assert_eq!(esc.trim(), "\"^[\" beginning-of-line");
}

/// For each key: the line "abc def ghi" with the cursor on the "g" (no suggestion for it), the key,
/// then the buffer and cursor. `on` false runs the same shell with the plugin off (no core), as
/// zsh alone.
fn key_outcomes(on: bool, rc: &str, keys: &[&str]) -> Vec<(String, usize)> {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: rc.into(),
        history: vec!["zzz last"],
        core_bin: if on {
            None
        } else {
            Some(PathBuf::from("/nonexistent"))
        },
        ..Default::default()
    });
    keys.iter()
        .map(|k| {
            z.send("\x15abc def ghi\x02\x02\x02");
            z.wait_state(|s| s.buffer == "abc def ghi" && s.cursor == 8);
            z.send(k);
            std::thread::sleep(Duration::from_millis(120));
            let s = z.state();
            (s.buffer, s.cursor)
        })
        .collect()
}

#[test]
fn esc_prefixed_keys_work_as_in_plain_zsh() {
    // Bound in plain zsh: the same result. ⌥→ and End are bound by us when free (tested above).
    let bound = [
        "\x1bb",
        "\x1bf",
        "\x1b[D",
        "\x1b[C",
        "\x1b[A",
        "\x1b[B",
        "\x1b.",
        "\x1b[200~pasted [x]\x1b[201~",
    ];
    // Not bound in plain zsh (-d, no terminfo keys): zsh itself inserts their tails ("~", ";5C")
    // because a prefix of them is bound; with our `^[` they must insert nothing at all.
    let unbound = [
        "\x1b[H",
        "\x1bOH",
        "\x1bOF",
        "\x1b[1;3D",
        "\x1b[3~",
        "\x1b[1;5C",
        "\x1b[1;5D",
        "\x1b[1;2C",
        "\x1bOP",
        "\x1b[15~",
        "\x1b[24~",
    ];
    for rc in ["", "KEYTIMEOUT=40"] {
        let plain = key_outcomes(false, rc, &bound);
        let ours = key_outcomes(true, rc, &bound);
        for (i, k) in bound.iter().enumerate() {
            assert_eq!(ours[i], plain[i], "{rc:?} key {k:?}");
        }
        for (k, got) in unbound.iter().zip(key_outcomes(true, rc, &unbound)) {
            assert_eq!(got.0, "abc def ghi", "{rc:?} key {k:?} inserted text");
        }
    }
}

#[test]
fn esc_in_isearch_ends_the_search_on_the_line_found() {
    // zsh alone waits after Esc in ⌃R for the rest of a sequence (no timeout while `^[` is
    // unbound); with our `^[` the search ends on the line found once KEYTIMEOUT passes, as Esc
    // does in bash. Design §6.
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["zzz last"],
        ..Default::default()
    });
    z.send("\x12zz");
    std::thread::sleep(Duration::from_millis(200));
    esc(&mut z);
    let s = z.wait_state(|s| s.buffer == "zzz last");
    assert_eq!(s.postdisplay, "", "{s:?}");
    z.send("\x05!"); // the search is over: ⌃E and a key edit the line
    z.wait_state(|s| s.buffer == "zzz last!");
}

#[test]
fn esc_after_a_list_longer_than_the_screen() {
    for opt in ["", "unsetopt alwayslastprompt"] {
        let mut z = ZshHarness::start(ZshOpts {
            rc_before: "command mkdir big; for i in {1000..1999}; do : > big/f$i; done".into(),
            rc_after: opt.into(),
            ..Default::default()
        });
        z.send("ls big/f\t");
        z.wait_state(|s| s.buffer == "ls big/f1");
        let mark = z.screen_now().len();
        z.send("\t");
        assert!(output_after(&mut z, mark, 400).contains("do you wish"));
        z.send("y");
        let mark = z.screen_now().len();
        std::thread::sleep(Duration::from_millis(400));
        esc(&mut z);
        let after = output_after(&mut z, mark, 200);
        assert!(!after.contains('\x07'), "{opt:?} beep: {after:?}");
        z.send("9");
        let s = z.wait_state(|s| s.buffer == "ls big/f19");
        assert_eq!(s.cursor, 10, "{opt:?} {s:?}");
        assert_no_errors_on_screen(&mut z);
    }
}

#[test]
fn vi_esc_enters_command_mode_and_hides_the_ghost() {
    let mut z = with_ghost(vi_opts());
    esc(&mut z);
    let s = z.wait_state(|s| s.keymap == "vicmd");
    assert_eq!(s.buffer, "git p", "{s:?}");
    assert_eq!(s.postdisplay, "", "{s:?}");
    assert!(s.region_highlight.is_empty(), "{s:?}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(z.state().postdisplay, "");
    esc(&mut z); // Esc in command mode: as before
    let s = z.state();
    assert_eq!(
        (s.keymap.as_str(), s.buffer.as_str()),
        ("vicmd", "git p"),
        "{s:?}"
    );
    z.send("A");
    z.wait_state(|s| s.keymap != "vicmd"); // insert mode reports `main`
    z.send("u");
    z.wait_state(|s| s.postdisplay == "sh origin main");
}

#[test]
fn vi_esc_clears_a_completion_list() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        ..vi_opts()
    });
    z.send("cd al\t");
    z.wait_state(|s| s.buffer == "cd alpha");
    let mark = z.screen_now().len();
    z.send("\t");
    assert!(printable(&output_after(&mut z, mark, 400)).contains("alpha3/"));
    let mark = z.screen_now().len();
    esc(&mut z);
    let after = output_after(&mut z, mark, 150);
    assert!(after.contains("\x1b[J"), "list not erased: {after:?}");
    z.wait_state(|s| s.keymap == "vicmd");
}

#[test]
fn bindkey_v_after_the_first_prompt_gets_tab_and_esc() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "bindkey -M viins '^[[9999~' _fuxx-test-dump\n\
                   bindkey -M vicmd '^[[9999~' _fuxx-test-dump"
            .into(),
        ..git_history()
    });
    z.run("bindkey -v");
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\t");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_fully_accepted(&s);
    z.send("\x15git p"); // ⌃U in viins: backward-kill-line
    z.wait_state(|s| s.postdisplay == "ush origin main");
    esc(&mut z);
    let s = z.wait_state(|s| s.keymap == "vicmd");
    assert_eq!(s.postdisplay, "", "{s:?}");
}

#[test]
fn sourcing_zshrc_again_keeps_tab_and_esc_working() {
    let mut z = ZshHarness::start(git_history());
    z.run("source ~/.zshrc");
    z.run("source ~/.zshrc");
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\t");
    let s = z.wait_state(|s| s.buffer != "git p");
    assert_fully_accepted(&s);
    z.send("\x15git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    esc(&mut z);
    let s = z.wait_state(|s| s.postdisplay.is_empty());
    assert_eq!(s.buffer, "git p");
    z.send("\x15");
    z.run("bindkey '^[' >| $HOME/esc");
    let esc = std::fs::read_to_string(z.home().join("esc")).unwrap();
    assert_eq!(esc.trim(), "\"^[\" fuxx-as-escape");
    assert_no_errors_on_screen(&mut z);
}

#[test]
fn keytimeout_is_left_alone() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "KEYTIMEOUT=37".into(),
        ..git_history()
    });
    z.run("print -r -- $KEYTIMEOUT >| $HOME/kt");
    let kt = std::fs::read_to_string(z.home().join("kt")).unwrap();
    assert_eq!(kt.trim(), "37");
}

// ---- Fix round 1 (review of the Tab/Esc change) ----

/// Esc, then (60 ms later, inside KEYTIMEOUT=40, as a separate write) `key`, on the line "zz".
fn esc_then(key: &str) -> common::LineState {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "KEYTIMEOUT=40".into(),
        ..git_history()
    });
    z.send("zz");
    z.wait_state(|s| s.buffer == "zz");
    z.send("\x1b");
    std::thread::sleep(Duration::from_millis(60));
    z.send(key);
    std::thread::sleep(Duration::from_millis(700));
    let s = z.state();
    let screen = printable(&z.screen_now()).to_lowercase();
    assert!(
        !screen.contains("not found") && !screen.contains("error"),
        "{key:?}: {screen:?}"
    );
    s
}

#[test]
fn a_key_right_after_esc_is_not_lost() {
    let s = esc_then("\x1b[A"); // ↑
    assert_eq!(s.buffer, "git push origin main", "↑: {s:?}");
    let s = esc_then("\x1b[200~X\nY\x1b[201~"); // a paste with a newline: inserted, not run
    assert_eq!(s.buffer, "zzX\nY", "paste: {s:?}");
    let s = esc_then("é");
    assert_eq!(s.buffer, "zzé", "é: {s:?}");
    let s = esc_then("j"); // Esc j is bound to nothing: the j is typed
    assert_eq!(s.buffer, "zzj", "j: {s:?}");
}

#[test]
fn esc_then_an_unbound_sequence_or_another_esc_does_nothing() {
    for key in ["\x1b[1;5C", "\x1b"] {
        let s = esc_then(key);
        assert_eq!((s.buffer.as_str(), s.cursor), ("zz", 2), "{key:?}: {s:?}");
    }
}

/// "cd al" then `keys` (400 ms apart, no state() in between), with the plugin on (the ghost
/// "pha1/x" hidden by Esc first) or off; the buffer at the end.
fn menu_keys(on: bool, compinit: bool, keys: &[&str]) -> String {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: DIRS.into(),
        rc_after: format!(
            "{}\nbindkey '^[[Z' reverse-menu-complete\nbindkey '^@' complete-word",
            if compinit { COMPINIT } else { "" }
        ),
        history: vec!["cd alpha1/x"],
        core_bin: if on {
            None
        } else {
            Some(PathBuf::from("/nonexistent"))
        },
        ..Default::default()
    });
    if on {
        type_until_ghost(&mut z, "cd al", "pha1/x");
        esc(&mut z);
        z.wait_state(|s| s.postdisplay.is_empty());
    } else {
        z.send("cd al");
        z.wait_state(|s| s.buffer == "cd al");
    }
    for k in keys {
        z.send(k);
        std::thread::sleep(Duration::from_millis(400));
        z.screen_now(); // read the output, or a full pty stalls the shell's next draw
    }
    z.state().buffer
}

#[test]
fn other_completion_keys_keep_the_ghost_off_as_tab_does() {
    let shift_tab = ["\t", "\t", "\t", "\t", "\x1b[Z", "\t"];
    let ctrl_space = ["\t", "\t", "\t", "\t", "\t", "\x00", "\t"];
    // With compinit the widgets are `completion:` ones; without, zsh's builtins.
    for compinit in [true, false] {
        for keys in [&shift_tab[..], &ctrl_space[..]] {
            let plain = menu_keys(false, compinit, keys);
            assert!(
                plain.starts_with("cd alpha") && !plain.ends_with('x'),
                "{plain:?}"
            );
            assert_eq!(
                menu_keys(true, compinit, keys),
                plain,
                "{compinit} {keys:?}"
            );
        }
    }
}

#[test]
fn ctrl_d_mid_line_deletes_and_asks_again() {
    // ⌃D (delete-char-or-list) is a completion widget only at the end of the line; mid-line it is
    // a plain delete, an edit like any other (compinit makes it a `completion:` widget).
    for rc in [COMPINIT, ""] {
        let mut z = with_ghost(ZshOpts {
            rc_after: rc.into(),
            ..git_history()
        });
        z.send("u");
        z.wait_state(|s| s.postdisplay == "sh origin main");
        z.send("\x02"); // ⌃B
        z.wait_state(|s| s.cursor == 5);
        z.send("\x04"); // ⌃D: deletes the "u"
        let s = z.wait_state(|s| s.buffer == "git p" && s.postdisplay == "ush origin main");
        assert_eq!(s.region_highlight, vec![our_entry(5, 20)], "{rc:?} {s:?}");
        z.send("\x06"); // ⌃F at the end accepts
        let s = z.wait_state(|s| s.buffer != "git p");
        assert_fully_accepted(&s);
    }
}

#[test]
fn ctrl_d_at_the_end_lists_and_keeps_the_ghost_off() {
    for rc in [COMPINIT, ""] {
        let mut z = ZshHarness::start(ZshOpts {
            rc_before: DIRS.into(),
            rc_after: rc.into(),
            history: vec!["cd alpha2/deep"],
            ..Default::default()
        });
        type_until_ghost(&mut z, "cd al", "pha2/deep");
        let mark = z.screen_now().len();
        z.send("\x04");
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            printable(&z.screen_now()[mark..]).contains("alpha3/"),
            "{rc:?}: no list"
        );
        let s = z.state();
        assert_eq!(
            (s.buffer.as_str(), s.postdisplay.as_str()),
            ("cd al", ""),
            "{rc:?} {s:?}"
        );
    }
}

/// The user's report (2026-11-13): in `Kerja`, `cd ` suggested `fuxx-cli`, which is only in
/// `Kerja/proj`. A `cd` to a folder that isn't there from the current folder is passed over for
/// the next match; from `Kerja/proj` the same entry is suggested.
#[test]
fn cd_to_a_folder_missing_here_is_passed_over_for_the_next_match() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "command mkdir -p Kerja/proj/fuxx-cli; cd Kerja".into(),
        history: vec!["cd proj", "cd fuxx-cli"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "cd ", "proj");
    z.send("\x15"); // ⌃U
    z.wait_state(|s| s.buffer.is_empty());
    z.run("cd proj");
    type_until_ghost(&mut z, "cd ", "fuxx-cli");
}

/// `cdpath` is forwarded with each request, so a folder found only through it is suggested.
#[test]
fn cd_to_a_folder_found_through_cdpath_is_suggested() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "command mkdir -p lib/sub here; cdpath=($HOME/lib); cd here".into(),
        history: vec!["cd sub", "cd nope"],
        ..Default::default()
    });
    type_until_ghost(&mut z, "cd ", "sub");
}

/// The suggest line the adapter sends for "a" with `cdpath` set by `rc` (a recording core).
fn suggest_line_with(rc: &str, tail: &str) {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"exec cat > "$HOME/wire.log""#),
        rc_before: rc.into(),
        ..Default::default()
    });
    z.send("a");
    let home = z.home().to_path_buf();
    let want = format!(
        "suggest{US}1{US}async{US}1{US}{}{US}a{tail}\n",
        home.display()
    );
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home).ends_with(&want)),
        "{rc:?} wire: {:?}",
        read_wire(&home)
    );
}

#[test]
fn suggest_carries_cdpath_one_folder_per_line() {
    suggest_line_with("cdpath=(/a '/b c')", &format!("{US}/a\u{1e}/b c"));
}

#[test]
fn cdpath_with_a_control_character_is_left_off_as_unknown() {
    suggest_line_with("cdpath=(/a $'/x\\ny')", "");
    suggest_line_with("cdpath=(/a $'/u\\x1fv')", "");
}

/// A `cd` or `pushd` alias or function (zoxide's `--cmd cd`, a wrapper) or `CDABLE_VARS` can reach
/// folders the core can't see, so the adapter leaves `cdpath` off and relative targets not found
/// here are kept (design §5.4).
#[test]
fn cd_wrapped_by_the_user_or_cdablevars_keeps_relative_targets() {
    for rc in [
        "cd() { builtin cd \"$@\" }",
        "alias cd='builtin cd'",
        "pushd() { builtin pushd \"$@\" }",
        "setopt cdablevars",
    ] {
        let mut z = ZshHarness::start(ZshOpts {
            rc_before: format!("command mkdir -p Kerja/proj/fuxx-cli; builtin cd Kerja\n{rc}"),
            history: vec!["cd fuxx-cli"],
            ..Default::default()
        });
        type_until_ghost(&mut z, "cd ", "fuxx-cli");
    }
}

/// The user's report after v0.0.4: in `~/Kerja`, `cd ` suggested `../..`, the newest `cd` that
/// works from there. A `cd` down into the current folder now ranks above one that works from
/// anywhere (design §5.4); `cd .` still suggests `../..`.
#[test]
fn cd_down_into_the_current_folder_ranks_above_a_newer_cd_up() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "command mkdir -p Kerja/proj; cd Kerja".into(),
        history: vec!["cd proj", "cd Kerja", "cd ../.."],
        ..Default::default()
    });
    type_until_ghost(&mut z, "cd ", "proj");
    z.send("\x15"); // ⌃U
    z.wait_state(|s| s.buffer.is_empty());
    type_until_ghost(&mut z, "cd .", "./..");
}

// ---- M1: coexistence, the data folder, `prev`, shell facts ----

/// Runs `print -r -- <expr>` at the prompt and returns what it printed.
fn var(z: &mut ZshHarness, expr: &str) -> String {
    let out = z.home().join("var.out");
    let _ = std::fs::remove_file(&out);
    z.run(&format!("print -r -- {expr} >| $HOME/var.out"));
    std::fs::read_to_string(&out)
        .unwrap()
        .trim_end_matches('\n')
        .to_string()
}

fn plugin_path() -> PathBuf {
    std::fs::canonicalize(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../adapters/zsh/fuxx-autosuggestions.plugin.zsh"),
    )
    .unwrap()
}

/// The lines of every context file under `root/context`.
fn context_lines(root: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join("context")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().into_string().unwrap();
        if name.len() == 32 {
            let text = std::fs::read_to_string(e.path()).unwrap();
            out.extend(text.lines().map(str::to_string));
        }
    }
    out
}

#[test]
fn second_copy_stays_off_and_first_keeps_working() {
    let dir = tempfile::tempdir().unwrap();
    let copy = std::fs::canonicalize(dir.path())
        .unwrap()
        .join("copy.plugin.zsh");
    let text = std::fs::read_to_string(plugin_path()).unwrap();
    let marked = text.replacen(
        "_fuxx_as_start() {\n",
        "_fuxx_as_start() {\n  : second-copy-marker\n",
        1,
    );
    assert_ne!(marked, text);
    std::fs::write(&copy, marked).unwrap();
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: format!("source '{}'", copy.display()),
        ..git_history()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x15");
    assert_eq!(
        var(&mut z, "\"${_FUXX_AS_SECOND[1]}\""),
        copy.display().to_string()
    );
    assert_eq!(
        var(&mut z, "\"$_FUXX_AS_FILE\""),
        plugin_path().display().to_string()
    );
    assert!(!var(&mut z, "\"${functions[_fuxx_as_start]}\"").contains("second-copy-marker"));
}

#[test]
fn zsh_autosuggestions_present_keeps_us_off() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "_zsh_autosuggest_start() { }".into(),
        ..git_history()
    });
    z.send("git p");
    std::thread::sleep(Duration::from_millis(300));
    let s = z.state();
    assert_eq!(s.postdisplay, "", "{s:?}");
    assert_eq!(s.core_pid, None, "{s:?}");
    z.send("\x15");
    assert_eq!(
        var(&mut z, "\"$_FUXX_AS_WHY\""),
        "conflict:zsh-autosuggestions"
    );
}

#[test]
fn zsh_autosuggestions_with_force_keeps_us_on() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "_zsh_autosuggest_start() { }; FUXX_AUTOSUGGESTIONS_FORCE=1".into(),
        ..git_history()
    });
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
}

#[test]
fn zsh_autosuggestions_loaded_later_stops_us() {
    let mut z = ZshHarness::start(git_history());
    let pid = z.wait_state(|s| s.core_pid.is_some()).core_pid.unwrap();
    z.run("_zsh_autosuggest_start() { }");
    assert!(
        poll(Duration::from_secs(3), || !alive(pid)),
        "core still running"
    );
    assert_eq!(
        var(&mut z, "\"$_FUXX_AS_WHY\""),
        "conflict:zsh-autosuggestions"
    );
    z.send("git p");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(z.state().postdisplay, "");
}

#[test]
fn warp_keeps_us_off_even_when_forced() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "export TERM_PROGRAM=WarpTerminal; FUXX_AUTOSUGGESTIONS_FORCE=1".into(),
        ..git_history()
    });
    assert_eq!(z.state().core_pid, None);
    assert_eq!(var(&mut z, "\"$_FUXX_AS_WHY\""), "conflict:warp");
}

#[test]
fn plugin_data_folder_is_used() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "export FUXX_PLUGIN_DATA=$HOME/pdata".into(),
        rc_after: "unset FUXX_PLUGIN_DATA".into(),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("make x");
    z.run("true");
    assert!(
        poll(Duration::from_secs(3), || !context_lines(
            &home.join("pdata")
        )
        .is_empty()),
        "no record under FUXX_PLUGIN_DATA"
    );
    assert!(!home.join(".local/share/fuxx-completes").exists());
    assert_eq!(
        var(&mut z, "\"$_FUXX_AS_DATA\""),
        home.join("pdata").display().to_string()
    );
}

#[test]
fn leading_space_command_never_makes_a_record() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "setopt histignorespace".into(),
        ..Default::default()
    });
    let root = z.home().join(".local/share/fuxx-completes");
    z.run(" secret-cmd");
    z.run("true");
    z.run("true");
    assert!(poll(Duration::from_secs(3), || context_lines(&root).len() == 1));
    std::thread::sleep(Duration::from_millis(300));
    let lines = context_lines(&root);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let secret = fuxx_completes_core::context::secret::Secret::load(&root)
        .unwrap()
        .unwrap();
    for hidden in [" secret-cmd", "secret-cmd"] {
        let key = secret.key_of(hidden).to_hex();
        assert!(
            !lines.iter().any(|l| l.contains(&key)),
            "{hidden:?} recorded"
        );
    }
    assert!(lines.iter().all(|l| !l.contains("secret")));
}

#[test]
fn prev_is_sent_for_the_pending_command() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(RECORDER),
        rc_before: "setopt histignorespace".into(),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("git add .");
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home)
            .lines()
            .any(|l| l.starts_with(&format!("prev{US}git add .{US}")))),
        "{:?}",
        read_wire(&home)
    );
    // A line the shell won't keep: the previous command is unknown.
    z.run(" hidden");
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home)
            .lines()
            .any(|l| l == format!("prev{US}"))),
        "{:?}",
        read_wire(&home)
    );
    assert!(!read_wire(&home).contains("hidden"));
}

#[test]
fn fzf_style_bindings_keep_working() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "fzf-history-widget() { typeset -g _hist=1 }; zle -N fzf-history-widget\n\
                    fzf-completion() { typeset -g _comp=1 }; zle -N fzf-completion"
            .into(),
        rc_after: "bindkey '^R' fzf-history-widget; bindkey '^I' fzf-completion".into(),
        ..Default::default()
    });
    z.run("true");
    z.send("\x12");
    std::thread::sleep(Duration::from_millis(100));
    z.send("x\t");
    std::thread::sleep(Duration::from_millis(100));
    z.send("\x15");
    assert_eq!(var(&mut z, "\"${_hist-}${_comp-}\""), "11");
}

#[test]
fn facts_list_bound_and_kept_keys() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "bindkey -e; bindkey '^[[F' beginning-of-line".into(),
        ..Default::default()
    });
    z.run("_fuxx_as_facts >| $HOME/facts");
    let facts = std::fs::read_to_string(z.home().join("facts")).unwrap();
    let lines: Vec<&str> = facts.lines().collect();
    for want in [
        "shell=zsh",
        "state=on",
        "key=emacs ^[[F kept:beginning-of-line",
        "key=emacs ^[[4~ bound",
        "shglob=off",
        "force=0",
    ] {
        assert!(lines.contains(&want), "{want:?} not in {facts}");
    }
    assert!(
        lines.contains(&format!("file={}", plugin_path().display()).as_str()),
        "{facts}"
    );
}

#[test]
fn doctor_function_passes_shell_facts() {
    let mut z = ZshHarness::start(ZshOpts::default());
    z.run("fuxx-completes doctor >| $HOME/doc");
    let doc = std::fs::read_to_string(z.home().join("doc")).unwrap();
    assert!(doc.lines().any(|l| l == "state        on"), "{doc}");
    assert!(
        doc.lines().any(|l| l.starts_with("keys         emacs ")),
        "{doc}"
    );
    assert!(
        doc.lines().any(|l| l.starts_with("shell        zsh ")),
        "{doc}"
    );
}

#[test]
fn forget_function_uses_the_plugin_data_folder() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "export FUXX_PLUGIN_DATA=$HOME/pdata".into(),
        rc_after: "unset FUXX_PLUGIN_DATA".into(),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("make x");
    z.run("true");
    assert!(poll(Duration::from_secs(3), || !context_lines(
        &home.join("pdata")
    )
    .is_empty()));
    z.run("fuxx-completes forget >| $HOME/out");
    let out = std::fs::read_to_string(home.join("out")).unwrap();
    assert!(out.starts_with("Removed the context files in"), "{out}");
    assert!(!home.join("pdata/context").exists());
    assert!(home.join("pdata").exists());
}

#[test]
fn existing_function_named_fuxx_completes_is_left_alone() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: "fuxx-completes() { print -r -- mine }".into(),
        ..Default::default()
    });
    z.run("fuxx-completes doctor >| $HOME/out");
    assert_eq!(
        std::fs::read_to_string(z.home().join("out")).unwrap(),
        "mine\n"
    );
}

#[test]
fn doctor_warns_when_shglob_is_on() {
    // Through the `fuxx-completes` function in a real interactive zsh (no pty: under shglob the
    // pty harness can't see commands run, with or without the plugin). `shglob` is set on its own
    // line, so the doctor line is parsed and run with it on.
    let home = tempfile::tempdir().unwrap();
    let script = format!(
        "source '{}'\n_fuxx_as_precmd\nsetopt shglob\nfuxx-completes doctor\n",
        plugin_path().display()
    );
    let out = Command::new(common::zsh_path())
        .args(["-f", "-i", "-c", &script])
        .current_dir(home.path())
        .env_clear()
        .env("HOME", home.path())
        .env("XDG_DATA_HOME", home.path().join("xdg"))
        .env("PATH", "/usr/bin:/bin")
        .env("FUXX_COMPLETES_BIN", env!("CARGO_BIN_EXE_fuxx-completes"))
        .output()
        .unwrap();
    let doc = String::from_utf8_lossy(&out.stdout);
    assert!(doc.contains("host mode"), "{doc}");
    assert!(
        doc.lines()
            .any(|l| l.starts_with("warning      shglob is on")),
        "{doc}"
    );
}

// ---- M1c: the suggestion list ----

const LIST_ON: &str = "FUXX_AUTOSUGGESTIONS_LIST=on; FUXX_AUTOSUGGESTIONS_LIST_DELAY=0.2";

fn git_list() -> ZshOpts {
    ZshOpts {
        history: vec!["git status", "git stash", "git push"],
        rc_before: LIST_ON.into(),
        ..Default::default()
    }
}

/// The item rows of the list (not the blank line above them).
fn rows(s: &common::LineState) -> Vec<String> {
    s.postdisplay
        .split('\n')
        .skip(1)
        .filter(|l| l.starts_with(BAR))
        .map(str::to_string)
        .collect()
}

/// Each row's start: the gutter bar (the user's pick, 2026-11-24).
const BAR: &str = "  ▎ ";

#[test]
fn list_appears_after_a_pause() {
    let mut z = ZshHarness::start(git_list());
    z.send("git s");
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    assert_eq!(
        s.postdisplay, "tash\n\n  ▎ 1  git stash\n  ▎ 2  git status",
        "{s:?}"
    );
    assert!(s.region_highlight.iter().any(|h| h.contains("fg=8")));
}

#[test]
fn no_list_while_typing() {
    let mut z = ZshHarness::start(git_list());
    for c in "git sta".chars() {
        z.send(&c.to_string());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!z.state().postdisplay.contains('\n'), "a list while typing");
    }
    z.wait_state(|s| s.postdisplay.contains('\n'));
}

#[test]
fn list_on_an_empty_line() {
    let mut z = ZshHarness::start(git_list());
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    assert_eq!(
        rows(&s),
        ["  ▎ 1  git push", "  ▎ 2  git stash", "  ▎ 3  git status"],
        "{s:?}"
    );
    assert_eq!(s.buffer, "");
}

#[test]
fn list_off_and_empty_off_settings() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["git status"],
        rc_before: format!("{LIST_ON}; FUXX_AUTOSUGGESTIONS_LIST_EMPTY=off"),
        ..Default::default()
    });
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        !z.state().postdisplay.contains('\n'),
        "a list on an empty line"
    );
    z.send("git");
    z.wait_state(|s| s.postdisplay.contains('\n'));
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["git status"],
        rc_before: "FUXX_AUTOSUGGESTIONS_LIST=off; FUXX_AUTOSUGGESTIONS_LIST_DELAY=0.2".into(),
        ..Default::default()
    });
    z.send("git");
    std::thread::sleep(Duration::from_millis(700));
    assert!(!z.state().postdisplay.contains('\n'), "a list while off");
}

#[test]
fn a_late_list_is_not_drawn() {
    let mut z = ZshHarness::start(git_list());
    z.send("git s");
    std::thread::sleep(Duration::from_millis(100));
    z.send("\x1b[D");
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        !z.state().postdisplay.contains('\n'),
        "the list of the earlier request"
    );
    z.wait_state(|s| s.postdisplay.contains('\n'));
}

#[test]
fn typing_closes_the_list() {
    let mut z = ZshHarness::start(git_list());
    z.send("git s");
    z.wait_state(|s| s.postdisplay.contains('\n'));
    z.send("t");
    let s = z.wait_state(|s| !s.postdisplay.contains('\n'));
    assert_eq!(s.buffer, "git st");
}

#[test]
fn narrow_terminal_rows_are_cut() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["git status --short --branch --untracked-files=all"],
        rc_before: LIST_ON.into(),
        size: Some((20, 12)),
        ..Default::default()
    });
    z.send("git");
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    for r in rows(&s) {
        assert!(r.chars().count() <= 19, "{r:?}");
        assert!(r.ends_with('…'), "{r:?}");
    }
}

#[test]
fn other_plugins_highlights_survive() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "mark() { region_highlight+=(\"0 1 fg=red\") }; zle -N mark; bindkey '^X^M' mark"
            .into(),
        ..git_list()
    });
    z.send("g\x18\x0d");
    z.send("it s");
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    // zsh moves other entries along as text is typed; theirs must still be there.
    let theirs = |s: &common::LineState| s.region_highlight.iter().any(|h| h.ends_with(" fg=red"));
    assert!(theirs(&s), "{s:?}");
    z.send("t");
    let s = z.wait_state(|s| !s.postdisplay.contains('\n'));
    assert!(theirs(&s), "{s:?}");
}

#[test]
fn no_list_after_a_completion() {
    let mut z = ZshHarness::start(git_list());
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tash");
    z.send("\x1b[D\t");
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        !z.state().postdisplay.contains('\n'),
        "a list under a completion"
    );
}

#[test]
fn fuxx_plugin_setting_wins_over_the_shell_variable() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["git a", "git b", "git c", "git d"],
        rc_before: format!(
            "{LIST_ON}; FUXX_AUTOSUGGESTIONS_LIST_SIZE=5; export FUXX_PLUGIN_SETTING_LIST_SIZE=2"
        ),
        rc_after: "unset FUXX_PLUGIN_SETTING_LIST_SIZE".into(),
        ..Default::default()
    });
    z.send("git ");
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    assert_eq!(rows(&s).len(), 2, "{s:?}");
    z.send("\x15");
    z.run("_fuxx_as_facts >| $HOME/facts");
    let facts = std::fs::read_to_string(z.home().join("facts")).unwrap();
    assert!(
        facts.lines().any(|l| l == "setting=list_size 2 fuxx"),
        "{facts}"
    );
    assert!(
        facts.lines().any(|l| l == "setting=list on shell"),
        "{facts}"
    );
    assert!(
        facts.lines().any(|l| l == "setting=list_empty on default"),
        "{facts}"
    );
}

// ---- M1c: the list keys ----

const LIST_KEYS: &str = "FUXX_AUTOSUGGESTIONS_LIST=on; FUXX_AUTOSUGGESTIONS_LIST_DELAY=0.4";

fn keys_list() -> ZshOpts {
    ZshOpts {
        history: vec!["git status", "git stash", "git push"],
        rc_before: LIST_KEYS.into(),
        ..Default::default()
    }
}

/// Types `typed` and waits for its list.
fn open_list(z: &mut ZshHarness, typed: &str) -> common::LineState {
    z.send(typed);
    z.wait_state(|s| s.postdisplay.contains('\n') && s.keymap == "fuxx-as-list")
}

const DOWN: &str = "\x1b[B";
const UP: &str = "\x1b[A";

#[test]
fn down_highlights_and_the_ghost_follows() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send(DOWN);
    let s = z.wait_state(|s| s.region_highlight.iter().any(|h| h.contains("fg=blue")));
    assert!(s.postdisplay.starts_with("tash\n"), "{s:?}");
    z.send(DOWN);
    let s = z.wait_state(|s| s.postdisplay.starts_with("tatus\n"));
    assert_eq!(s.buffer, "git s");
}

#[test]
fn up_with_nothing_highlighted_is_history() {
    let mut z = ZshHarness::start(keys_list());
    z.wait_state(|s| s.postdisplay.contains('\n'));
    z.send(UP);
    let s = z.wait_state(|s| s.buffer == "git push");
    assert_ne!(s.keymap, "fuxx-as-list", "{s:?}");
}

#[test]
fn up_inside_the_list_moves_up() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send(DOWN);
    z.send(DOWN);
    z.wait_state(|s| s.postdisplay.starts_with("tatus\n"));
    z.send(UP);
    z.wait_state(|s| s.postdisplay.starts_with("tash\n"));
}

#[test]
fn alt_digit_puts_the_item_in_the_line() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("\x1b2");
    let s = z.wait_state(|s| s.buffer == "git status");
    assert_eq!(s.cursor, "git status".len());
    assert_eq!(s.keymap, "main");
    assert!(!s.postdisplay.contains('\n'), "{s:?}");
}

#[test]
fn option_characters_pick_too() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("¡");
    z.wait_state(|s| s.buffer == "git stash");
}

#[test]
fn option_characters_type_when_no_list() {
    let mut z = ZshHarness::start(keys_list());
    z.send("echo £");
    let s = z.wait_state(|s| s.buffer == "echo £");
    assert_eq!(s.keymap, "main");
}

#[test]
fn enter_with_a_highlight_inserts_without_running() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send(DOWN);
    z.wait_state(|s| s.region_highlight.iter().any(|h| h.contains("fg=blue")));
    z.send("\r");
    let s = z.wait_state(|s| s.buffer == "git stash");
    assert_eq!(s.keymap, "main");
}

#[test]
fn enter_without_a_highlight_runs_the_line() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["true one"],
        rc_before: LIST_KEYS.into(),
        ..Default::default()
    });
    open_list(&mut z, "true");
    z.send("\r");
    let s = z.wait_state(|s| s.buffer.is_empty());
    assert_ne!(s.keymap, "fuxx-as-list");
}

#[test]
fn tab_with_a_highlight_inserts() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send(DOWN);
    z.send(DOWN);
    z.wait_state(|s| s.postdisplay.starts_with("tatus\n"));
    z.send("\t");
    z.wait_state(|s| s.buffer == "git status");
}

#[test]
fn tab_without_a_highlight_is_todays_tab() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("\t");
    let s = z.wait_state(|s| s.buffer == "git stash");
    assert_eq!(s.keymap, "main");
}

#[test]
fn esc_closes_the_list_and_the_ghost() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("\x1b");
    let s = z.wait_state(|s| s.postdisplay.is_empty());
    assert_eq!((s.buffer.as_str(), s.keymap.as_str()), ("git s", "main"));
}

#[test]
fn pick_beyond_the_list_does_nothing() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("\x1b5");
    std::thread::sleep(Duration::from_millis(150));
    let s = z.state();
    assert_eq!(s.buffer, "git s");
    assert_eq!(s.keymap, "fuxx-as-list");
}

#[test]
fn vi_mode_list_and_esc_enters_vicmd() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "bindkey -v\n\
                   bindkey -M viins '^[[9999~' _fuxx-test-dump\n\
                   bindkey -M vicmd '^[[9999~' _fuxx-test-dump"
            .into(),
        ..keys_list()
    });
    open_list(&mut z, "git s");
    z.send("\x1b");
    let s = z.wait_state(|s| s.keymap == "vicmd");
    assert!(!s.postdisplay.contains('\n'), "{s:?}");
}

#[test]
fn keymap_is_restored_after_every_close() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("t");
    let s = z.wait_state(|s| s.buffer == "git st");
    assert_eq!(s.keymap, "main");
    open_list(&mut z, "");
    z.send("\x15");
    let s = z.wait_state(|s| s.buffer.is_empty());
    assert_eq!(s.keymap, "main");
}

// ---- M1c review fixes ----

#[test]
fn first_key_down_enters_the_list() {
    let mut z = ZshHarness::start(keys_list());
    z.send("git s");
    assert!(z.wait_screen("▎ 2  git status"));
    z.send(DOWN);
    let s = z.wait_state(|s| s.region_highlight.iter().any(|h| h.contains("fg=blue")));
    assert!(s.postdisplay.starts_with("tash\n"), "{s:?}");
}

#[test]
fn first_key_alt_digit_picks() {
    let mut z = ZshHarness::start(keys_list());
    z.send("git s");
    assert!(z.wait_screen("▎ 2  git status"));
    z.send("\x1b2");
    z.wait_state(|s| s.buffer == "git status");
    z.send("x");
    z.wait_state(|s| s.buffer == "git statusx");
}

#[test]
fn first_key_option_char_picks() {
    let mut z = ZshHarness::start(keys_list());
    z.send("git s");
    assert!(z.wait_screen("▎ 2  git status"));
    z.send("¡");
    z.wait_state(|s| s.buffer == "git stash");
}

#[test]
fn ctrl_c_leaves_no_stale_list() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("\x03");
    z.wait_state(|s| s.buffer.is_empty() && s.postdisplay.contains('\n'));
    z.send("\x1b[C");
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(z.state().buffer, "");
}

#[test]
fn unbound_sequence_tail_is_dropped_with_the_list_open() {
    let mut z = ZshHarness::start(keys_list());
    open_list(&mut z, "git s");
    z.send("\x1b[1;5C");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(z.state().buffer, "git s");
}

#[test]
fn vi_esc_then_moves_bring_no_ghost_back() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "bindkey -v\n\
                   bindkey -M viins '^[[9999~' _fuxx-test-dump\n\
                   bindkey -M vicmd '^[[9999~' _fuxx-test-dump"
            .into(),
        ..keys_list()
    });
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tash");
    z.send("\x1b");
    z.wait_state(|s| s.keymap == "vicmd");
    z.send("h");
    z.send("l");
    std::thread::sleep(Duration::from_millis(300));
    z.send("A");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(z.state().buffer, "git s");
}

#[test]
fn no_list_over_a_completion_after_a_move() {
    let mut z = ZshHarness::start(keys_list());
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tash");
    z.send("\x1b[D\t");
    std::thread::sleep(Duration::from_millis(100));
    z.send("\x1b[D");
    std::thread::sleep(Duration::from_millis(900));
    assert!(
        !z.state().postdisplay.contains('\n'),
        "a list over a completion"
    );
}

#[test]
fn no_list_over_ctrl_r() {
    let mut z = ZshHarness::start(keys_list());
    z.send("git s\x12");
    std::thread::sleep(Duration::from_millis(900));
    z.send("\x07");
    let s = z.state();
    assert_ne!(s.keymap, "fuxx-as-list", "{s:?}");
    assert!(!s.postdisplay.contains('\n'), "{s:?}");
}

/// Width on screen: the CJK characters used here take two columns.
fn width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            if ('\u{3000}'..='\u{9fff}').contains(&c) {
                2
            } else {
                1
            }
        })
        .sum()
}

#[test]
fn wide_characters_are_cut_by_width() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["echo 日本語日本語日本語日本語日本語日本語"],
        rc_before: LIST_KEYS.into(),
        size: Some((30, 12)),
        ..Default::default()
    });
    z.send("echo");
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    for r in rows(&s) {
        assert!(width(&r) <= 29, "{r:?} is {} columns", width(&r));
        assert!(r.ends_with('…'), "{r:?}");
    }
}

#[test]
fn hostile_user_variables_print_nothing() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: format!("{LIST_KEYS}; typeset -r cand=x; on='1+'; off='1+'"),
        ..keys_list()
    });
    open_list(&mut z, "git s");
    let screen = z.screen_now();
    assert!(
        !screen.contains("read-only") && !screen.contains("bad math"),
        "{screen:?}"
    );
}

#[test]
fn macro_binding_passes_through_quietly() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: "bindkey -s '^[[A' 'hello'".into(),
        ..keys_list()
    });
    z.wait_state(|s| s.postdisplay.contains('\n'));
    z.send(UP);
    std::thread::sleep(Duration::from_millis(200));
    let screen = z.screen_now();
    assert!(!screen.contains("No such widget"), "{screen:?}");
}

// ---- M1c: the look (spec §9) ----

/// The look (the user's pick, 2026-11-24): a blank line under the input, rows `  ▎ N  item`
/// all greyed, no title, no hint; the selected row's bar in the accent colour (blue) and its
/// command at normal brightness.
#[test]
fn list_is_a_greyed_gutter_list() {
    let mut z = ZshHarness::start(keys_list());
    let s = open_list(&mut z, "git s");
    let lines: Vec<&str> = s.postdisplay.split('\n').collect();
    assert_eq!(lines[1], "", "a blank line under the input: {s:?}");
    assert!(lines[2..].iter().all(|l| l.starts_with(BAR)), "{s:?}");
    assert!(!s.postdisplay.contains("Suggestions"), "{s:?}");
    assert!(!s.postdisplay.contains("pick"), "{s:?}");
    assert!(
        !s.region_highlight.iter().any(|h| h.contains("fg=blue")),
        "nothing selected, nothing in the accent: {s:?}"
    );
    assert!(
        !s.region_highlight.iter().any(|h| h.contains("bg=")),
        "{s:?}"
    );
    z.send(DOWN);
    let s = z.wait_state(|s| s.region_highlight.iter().any(|h| h.contains("fg=blue")));
    assert!(
        s.postdisplay.split('\n').any(|l| l == "  ▎ 1  git stash"),
        "{s:?}"
    );
}

#[test]
fn short_window_keeps_every_item() {
    let mut z = ZshHarness::start(ZshOpts {
        size: Some((40, 7)),
        ..keys_list()
    });
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    let lines: Vec<&str> = s.postdisplay.split('\n').collect();
    assert_eq!(lines[1], "", "{s:?}");
    assert_eq!(rows(&s).len(), 3, "{s:?}");
}

// ---- M1d: the fix after a failure ----

#[test]
fn prev_carries_the_status() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(RECORDER),
        ..Default::default()
    });
    let home = z.home().to_path_buf();
    z.run("false");
    z.run("true");
    assert!(
        poll(Duration::from_secs(3), || {
            let w = read_wire(&home);
            w.lines().any(|l| l == format!("prev{US}false{US}1"))
                && w.lines().any(|l| l == format!("prev{US}true{US}0"))
        }),
        "{:?}",
        read_wire(&home)
    );
}

/// M1d §4.4: after `lss` (not found), the empty line shows `ls`, even with the list off; → takes
/// it and nothing runs.
#[test]
fn fix_shows_on_the_empty_line_after_a_failure() {
    let mut z = ZshHarness::start(ZshOpts::default());
    z.run("ls");
    z.run("lss");
    z.wait_state(|s| s.buffer.is_empty() && s.postdisplay == "ls");
    z.send("\x1b[C");
    z.wait_state(|s| s.buffer == "ls" && s.postdisplay.is_empty());
}

#[test]
fn package_manager_fix() {
    let mut z = ZshHarness::start(ZshOpts::default());
    let proj = z.home().join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
    std::fs::write(proj.join("pnpm-lock.yaml"), "").unwrap();
    z.run("cd proj");
    // One request in the folder starts its project detection.
    z.send("n");
    std::thread::sleep(Duration::from_millis(400));
    z.send("\x15");
    z.run("npm run dev");
    z.wait_state(|s| s.buffer.is_empty() && s.postdisplay == "pnpm run dev");
}

/// Review Focus 4: no fix after ⌃C's 130 or a real failure of a real command.
#[test]
fn no_fix_after_ctrl_c_status_or_a_real_failure() {
    let mut z = ZshHarness::start(ZshOpts::default());
    z.run("ls");
    z.run("sh -c 'exit 130'");
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(z.state().postdisplay, "", "after 130");
    z.run("sh -c 'exit 1'");
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(z.state().postdisplay, "", "after a real failure");
    z.run("lss");
    z.wait_state(|s| s.buffer.is_empty() && s.postdisplay == "ls");
}

/// Review Focus 4: Enter on the empty line with a fix showing runs nothing.
#[test]
fn enter_on_a_fix_runs_nothing() {
    let mut z = ZshHarness::start(ZshOpts::default());
    std::fs::write(z.home().join("MARKER-FILE"), "").unwrap();
    z.run("ls");
    z.run("lss");
    z.wait_state(|s| s.buffer.is_empty() && s.postdisplay == "ls");
    let mark = z.screen_now().len();
    z.run("");
    std::thread::sleep(Duration::from_millis(300));
    let after = z.screen_now()[mark..].to_string();
    assert!(!after.contains("MARKER-FILE"), "ls ran: {after:?}");
}

// ---- M1d: `fuxx-completes why` through the shell function ----

#[test]
fn the_shell_function_passes_cwd_and_histfile_to_why() {
    let mut z = ZshHarness::start(ZshOpts {
        history: vec!["git status"],
        ..Default::default()
    });
    let home = z.home().display().to_string();
    z.run("fuxx-completes why git status");
    let screen = printable(&z.screen_now());
    assert!(screen.contains(&format!("folder     {home}")), "{screen}");
    assert!(screen.contains("history    in your history"), "{screen}");
}

// ---- M2: the host channel (design §5.5) ----

use fuxx_completes_core::host::{encode_accept, scan, HostMessage};

const HOST: &str = "export FUXX_COMPLETES_HOST=1";

/// The host messages the shell has written so far.
fn host_msgs(z: &mut ZshHarness) -> Vec<HostMessage> {
    z.screen_now();
    scan(z.bytes())
}

/// Waits (3 s) until a `Buffer` message holds `buffer`, and returns its id.
fn wait_buffer(z: &mut ZshHarness, buffer: &str) -> u64 {
    let mut id = None;
    poll(Duration::from_secs(3), || {
        id = host_msgs(z).iter().rev().find_map(|m| match m {
            HostMessage::Buffer { id, buffer: b, .. } if b == buffer => Some(*id),
            _ => None,
        });
        id.is_some()
    });
    id.unwrap_or_else(|| panic!("no Buffer {buffer:?}: {:?}", host_msgs(z)))
}

#[test]
fn host_mode_forwards_facts_and_buffer() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        ..git_history()
    });
    let home = z.home().to_path_buf();
    z.send("git s");
    wait_buffer(&mut z, "git s");
    let msgs = host_msgs(&mut z);
    assert!(
        matches!(&msgs[0], HostMessage::Hello { shell, history_format, history_path: Some(p), .. }
            if shell == "zsh" && history_format == "zsh" && p == &z.histfile()),
        "{msgs:?}"
    );
    assert!(
        msgs.iter().any(
            |m| matches!(m, HostMessage::Buffer { cursor: 5, buffer, cwd, .. }
            if buffer == "git s" && cwd == &home)
        ),
        "{msgs:?}"
    );
    z.send("\x15"); // ⌃U
    z.run("false");
    assert!(
        poll(Duration::from_secs(3), || host_msgs(&mut z)
            .contains(&HostMessage::Clear)),
        "{:?}",
        host_msgs(&mut z)
    );
    z.run("true");
    let msgs = host_msgs(&mut z);
    assert!(
        msgs.iter().any(
            |m| matches!(m, HostMessage::Prev { command: Some(c), status: Some(1) } if c == "false")
        ),
        "{msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| matches!(m, HostMessage::Ran { command, status: 1, cwd, .. } if command == "false" && cwd == &home)),
        "{msgs:?}"
    );
}

#[test]
fn host_mode_starts_no_core_and_draws_nothing() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        core_script: Some("exec cat > \"$HOME/wire.log\""),
        ..git_history()
    });
    z.send("git s");
    wait_buffer(&mut z, "git s");
    let s = z.state();
    assert_eq!(s.postdisplay, "");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!z.home().join("wire.log").exists(), "a core was started");
}

#[test]
fn accept_from_host_sets_the_line() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        ..git_history()
    });
    z.send("git s");
    let id = wait_buffer(&mut z, "git s");
    z.send_bytes(&encode_accept(id, "git status", 10));
    let s = z.wait_state(|s| s.buffer == "git status");
    assert_eq!(s.cursor, 10);
}

#[test]
fn stale_or_broken_accept_does_nothing() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        ..git_history()
    });
    z.send("git s");
    let id = wait_buffer(&mut z, "git s");
    let mark = z.screen_now().len();
    z.send_bytes(&encode_accept(id + 100, "git status", 10)); // an old or unknown id
    z.send_bytes(b"\x1b[7701~!!!!\x07"); // bad base64
    let mut cut = encode_accept(id, "git status", 10);
    cut.pop(); // no BEL
    z.send_bytes(&cut);
    std::thread::sleep(Duration::from_millis(200));
    let s = z.state();
    assert_eq!(s.buffer, "git s");
    let after = printable(&z.screen_now()[mark..]);
    assert!(
        !after.contains("!!!") && !after.contains("Z2l0"),
        "stray characters: {after:?}"
    );
}

#[test]
fn no_sequence_without_the_variable() {
    let mut z = ZshHarness::start(git_history());
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tatus");
    z.send("\x15");
    z.run("true");
    assert!(
        !z.screen_now().contains("\x1b]7701"),
        "an OSC 7701 reached the terminal"
    );
}

#[test]
fn tmux_falls_back_to_normal_mode() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: format!("{HOST}; export TMUX=/tmp/x"),
        ..git_history()
    });
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tatus");
    assert!(
        !z.screen_now().contains("\x1b]7701"),
        "an OSC 7701 inside tmux"
    );
}

#[test]
fn nothing_before_the_first_prompt() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        ..git_history()
    });
    z.send("git s");
    wait_buffer(&mut z, "git s");
    let screen = z.screen_now();
    let prompt = screen.find("READY> ").unwrap();
    assert!(!screen[..prompt].contains("\x1b]7701"), "{screen:?}");
}

#[test]
fn doctor_shows_host_mode() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        ..git_history()
    });
    z.run("fuxx-completes doctor");
    let screen = printable(&z.screen_now());
    assert!(screen.contains("host mode    on"), "{screen}");
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: format!("{HOST}; export TMUX=/tmp/x"),
        ..git_history()
    });
    z.run("fuxx-completes doctor");
    let screen = printable(&z.screen_now());
    assert!(screen.contains("host mode    off (tmux)"), "{screen}");
}

/// Review fix: a long accept (about 4 KB of base64: 995 three-byte characters) is read whole,
/// nothing typed.
#[test]
fn long_accept_from_host_is_read_whole() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_before: HOST.into(),
        ..git_history()
    });
    z.send("echo x");
    let id = wait_buffer(&mut z, "echo x");
    let long = format!("echo {}", "語".repeat(995));
    z.send_bytes(&encode_accept(id, &long, 1000));
    let s = z.wait_state(|s| s.buffer.chars().count() == 1000);
    assert_eq!(s.buffer, long);
    assert_eq!(s.cursor, 1000);
}

/// Review Focus 3 (M3): the shapes plugin managers load the file in. A copy in a folder with a
/// space, reached through a symlinked folder (oh-my-zsh's `custom/plugins/<name>`), sourced from
/// inside a function (zinit, antidote). It finds itself, loads once, and `source ~/.zshrc` again
/// keeps the one core.
#[test]
fn loads_through_plugin_manager_shapes() {
    let rc = format!(
        "[[ -e \"$HOME/My Plugins/zsh/fuxx-autosuggestions.plugin.zsh\" ]] || {{\n\
           mkdir -p \"$HOME/My Plugins/zsh\" \"$HOME/.oh-my-zsh/custom/plugins\"\n\
           cp '{plugin}' \"$HOME/My Plugins/zsh/\"\n\
           ln -s \"$HOME/My Plugins/zsh\" \"$HOME/.oh-my-zsh/custom/plugins/fuxx-autosuggestions\"\n\
         }}\n\
         load_plugin() {{ source \"$1\"; }}\n\
         load_plugin \"$HOME/.oh-my-zsh/custom/plugins/fuxx-autosuggestions/fuxx-autosuggestions.plugin.zsh\"",
        plugin = plugin_path().display()
    );
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: rc,
        skip_plugin: true,
        ..git_history()
    });
    let real = std::fs::canonicalize(z.home())
        .unwrap()
        .join("My Plugins/zsh/fuxx-autosuggestions.plugin.zsh");
    z.send("git s");
    let pid = z.wait_state(|s| s.postdisplay == "tatus").core_pid;
    assert!(pid.is_some());
    z.send("\x15");
    assert_eq!(
        var(&mut z, "\"$_FUXX_AS_FILE\""),
        real.display().to_string()
    );
    z.run("source ~/.zshrc");
    assert_eq!(var(&mut z, "${#_FUXX_AS_SECOND}"), "0");
    assert_eq!(
        z.state().core_pid,
        pid,
        "a second core after source ~/.zshrc"
    );
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tatus");
}

/// Review Focus 2 (M3): Homebrew's copy sourced in `.zshrc`, then fuxx's plugin copy (from a
/// folder with spaces, `FUXX_PLUGIN_DATA` set while it is sourced), as fuxx does after `.zshrc`.
/// The first copy runs, the second stays off, `doctor` names both, and the data stays where the
/// running copy keeps it (`XDG_DATA_HOME`), not in fuxx's folder.
#[test]
fn brew_copy_and_fuxx_copy_one_runs() {
    let rc = format!(
        "mkdir -p \"$HOME/brew/share/fuxx-completes/zsh\" \"$HOME/Library/Application Support/fuxx/plugins/x/shell\"\n\
         cp '{plugin}' \"$HOME/brew/share/fuxx-completes/zsh/\"\n\
         cp '{plugin}' \"$HOME/Library/Application Support/fuxx/plugins/x/shell/\"\n\
         source \"$HOME/brew/share/fuxx-completes/zsh/fuxx-autosuggestions.plugin.zsh\"\n\
         export FUXX_PLUGIN_DATA=\"$HOME/Library/Application Support/fuxx/plugin-data/x\"\n\
         source \"$HOME/Library/Application Support/fuxx/plugins/x/shell/fuxx-autosuggestions.plugin.zsh\"\n\
         unset FUXX_PLUGIN_DATA",
        plugin = plugin_path().display()
    );
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: rc,
        skip_plugin: true,
        ..git_history()
    });
    let home = std::fs::canonicalize(z.home()).unwrap();
    let a = home.join("brew/share/fuxx-completes/zsh/fuxx-autosuggestions.plugin.zsh");
    let b = home
        .join("Library/Application Support/fuxx/plugins/x/shell/fuxx-autosuggestions.plugin.zsh");
    z.send("git s");
    z.wait_state(|s| s.postdisplay == "tatus" && s.core_pid.is_some());
    z.send("\x15");
    z.run("fuxx-completes doctor >| $HOME/doc");
    let doc = std::fs::read_to_string(home.join("doc")).unwrap();
    assert!(doc.lines().any(|l| l == "state        on"), "{doc}");
    assert!(
        doc.lines()
            .any(|l| l == format!("copy         {}", a.display())),
        "{doc}"
    );
    assert!(
        doc.lines()
            .any(|l| l == format!("copy         second copy stayed off: {}", b.display())),
        "{doc}"
    );
    z.run("make x");
    z.run("true");
    assert!(
        poll(Duration::from_secs(3), || !context_lines(
            &home.join(".local/share/fuxx-completes")
        )
        .is_empty()),
        "no record under XDG_DATA_HOME"
    );
    assert!(!home
        .join("Library/Application Support/fuxx/plugin-data")
        .exists());
    assert_eq!(var(&mut z, "\"$_FUXX_AS_DATA\""), "");
}

// The idle-sleep chore (2026-12-12): an idle core says `idle` and exits; the shell marks it
// `asleep` and starts a new one at the next prompt or key.

/// rc lines: a 1-second idle time and a key (`^[[9998~`) that writes `$_FUXX_AS_STATE` to
/// `$HOME/st` without running a command (a command line would wake the core).
fn idle_rc() -> String {
    "_FUXX_AS_IDLE_SECS=1\n\
     _t_st() { print -r -- $_FUXX_AS_STATE >| $HOME/st }\n\
     zle -N _t_st\n\
     bindkey '^[[9998~' _t_st"
        .into()
}

fn adapter_state(z: &mut ZshHarness) -> String {
    let st = z.home().join("st");
    let _ = std::fs::remove_file(&st);
    z.send("\x1b[9998~");
    assert!(
        poll(Duration::from_secs(3), || std::fs::read_to_string(&st)
            .is_ok()),
        "no state written"
    );
    std::fs::read_to_string(&st).unwrap().trim().to_string()
}

#[test]
fn sends_idlecfg_after_hello() {
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(r#"exec cat > "$HOME/wire.log""#),
        ..Default::default()
    });
    z.send("abc");
    let home = z.home().to_path_buf();
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home)
            .contains("suggest")),
        "wire: {:?}",
        read_wire(&home)
    );
    let wire = read_wire(&home);
    let lines: Vec<&str> = wire.lines().collect();
    assert!(lines[0].starts_with("hello"), "{wire:?}");
    assert_eq!(lines[1], format!("idlecfg{US}600"), "{wire:?}");
}

#[test]
fn an_idle_core_sleeps_and_typing_wakes_it() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: idle_rc(),
        ..git_history()
    });
    z.send("git p");
    let first = z
        .wait_state(|s| s.postdisplay == "ush origin main")
        .core_pid
        .expect("core pid");
    z.send("\x15"); // ^U: an empty line sends nothing, so the idle clock runs
    assert!(
        poll(Duration::from_secs(3), || !alive(first)),
        "core {first} never went to sleep"
    );
    let s = z.wait_state(|s| s.core_pid.is_none());
    assert_eq!(s.buffer, "");
    assert_eq!(adapter_state(&mut z), "asleep");
    let screen = printable(&z.screen_now()).to_lowercase();
    assert!(
        !screen.contains("fuxx") && !screen.contains("error"),
        "{screen:?}"
    );
    z.send("git p");
    let s = z.wait_state(|s| s.postdisplay == "ush origin main" && s.core_pid.is_some());
    assert_ne!(s.core_pid, Some(first));
    assert_eq!(adapter_state(&mut z), "on");
}

#[test]
fn a_long_command_wakes_the_core_and_its_report_arrives() {
    // The real core behind a recorder: each core's lines go to wire.log, and the pid of each
    // core started is appended to cores.
    let real = env!("CARGO_BIN_EXE_fuxx-completes");
    let mut z = ZshHarness::start(ZshOpts {
        core_script: Some(
            r#"echo $$ >> "$HOME/cores"; tee -a "$HOME/wire.log" | "$REAL_CORE" serve"#,
        ),
        rc_before: format!("export REAL_CORE='{real}'"),
        rc_after: idle_rc(),
        ..git_history()
    });
    let home = z.home().to_path_buf();
    // The first core is up and answering before the command (a core started late under load
    // reads its queued lines late, and its idle clock with them).
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main");
    z.send("\x15");
    z.run("sleep 3; echo marker");
    let starts = || {
        std::fs::read_to_string(home.join("cores"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    assert!(
        poll(Duration::from_secs(3), || starts() == 2),
        "cores started: {}",
        starts()
    );
    let prev = format!("prev{US}sleep 3; echo marker{US}0");
    assert!(
        poll(Duration::from_secs(3), || read_wire(&home).contains(&prev)),
        "wire: {:?}",
        read_wire(&home)
    );
    let wire = read_wire(&home);
    let second_hello = wire
        .match_indices("hello")
        .nth(1)
        .expect("a second hello")
        .0;
    assert!(
        wire[second_hello..].contains(&prev),
        "the report went to the sleeping core: {wire:?}"
    );
    assert_eq!(adapter_state(&mut z), "on");
}

#[test]
fn the_ghost_text_and_list_stay_when_the_core_sleeps() {
    // Both are still right, and taking one needs no core (final review of the idle chore).
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: idle_rc(),
        ..git_list()
    });
    z.send("git s");
    let s = z.wait_state(|s| s.postdisplay.contains('\n'));
    let shown = s.postdisplay.clone();
    let pid = s.core_pid.expect("core pid");
    assert!(
        poll(Duration::from_secs(3), || !alive(pid)),
        "core {pid} never went to sleep"
    );
    z.wait_state(|s| s.core_pid.is_none());
    assert_eq!(adapter_state(&mut z), "asleep");
    assert_eq!(z.state().postdisplay, shown);
    z.send("\x1b2");
    z.wait_state(|s| s.buffer == "git status");
}

#[test]
fn a_woken_core_keeps_the_keys_ours() {
    let mut z = ZshHarness::start(ZshOpts {
        rc_after: idle_rc(),
        ..git_history()
    });
    z.send("git p");
    let first = z
        .wait_state(|s| s.postdisplay == "ush origin main")
        .core_pid
        .expect("core pid");
    z.send("\x15");
    assert!(poll(Duration::from_secs(3), || !alive(first)));
    z.wait_state(|s| s.core_pid.is_none());
    z.send("git p");
    z.wait_state(|s| s.postdisplay == "ush origin main" && s.core_pid.is_some());
    z.send("\x15");
    z.run("fuxx-completes doctor >| $HOME/doc");
    let doc = std::fs::read_to_string(z.home().join("doc")).unwrap();
    assert!(doc.lines().any(|l| l == "state        on"), "{doc}");
    assert!(!doc.contains(" kept"), "our keys reported as kept: {doc}");
}
