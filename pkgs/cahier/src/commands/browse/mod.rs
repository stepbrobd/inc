//! `cahier browse`

mod app;
mod draw;
mod page;

use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::{self, Command};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::Context;
use nix::sys::signal::{SigSet, Signal, kill};
use nix::unistd::Pid;
use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::Show;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{EnterAlternateScreen, enable_raw_mode};

use crate::cli::cahier;
use crate::config::Config;
use crate::exit::Exit;
use crate::search::cache_dir;
use app::{Act, App};

/// Shows the entries in the terminal until the user quits, and writes nothing to the wiki
///
/// The terminal is left as it was found, also after an error, a panic or SIGTERM. Without one on stdin and stdout,
/// or with `--json`, it is a usage error.
pub fn run(root: &Path, cfg: &Config, json: bool) -> anyhow::Result<Exit> {
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!(
            "browse needs a terminal, {} find prints search results",
            cahier()
        );
        return Ok(Exit::Usage);
    }
    restore_on_sigterm()?;
    let result = browse(root, cfg);
    restore();
    result.map(|()| Exit::Ok)
}

fn browse(root: &Path, cfg: &Config) -> anyhow::Result<()> {
    let (root, cache) = cache_dir(root)?;
    let mut terminal = ratatui::try_init().context("Cannot set up the terminal")?;
    let wait = "Reading the wiki, which takes longer when the search index is built first";
    terminal.draw(|frame| frame.render_widget(wait, frame.area()))?;
    interact(&mut terminal, &mut App::new(&root, cfg, cache)?)
}

// ratatui leaves the cursor hidden
fn restore() {
    ratatui::restore();
    // nobody is left to tell when stdout is gone
    let _ = execute!(io::stdout(), Show);
}

/// The process of the editor, 0 without one
static EDITOR: AtomicI32 = AtomicI32::new(0);

/// Held while the editor has the terminal
static LENT: Mutex<()> = Mutex::new(());

// blocks the signal here and in every thread started later, so that only the waiting thread takes it
//
// the editor gets it too and gives the terminal back before this process ends
fn restore_on_sigterm() -> anyhow::Result<()> {
    let signal = sigterm();
    signal.thread_block()?;
    thread::spawn(move || {
        if signal.wait().is_ok() {
            let editor = EDITOR.load(Ordering::SeqCst);
            if editor != 0 {
                // it may have ended in the meantime
                let _ = kill(Pid::from_raw(editor), Signal::SIGTERM);
            }
            let _lent = LENT.lock();
            restore();
            process::exit(128 + Signal::SIGTERM as i32);
        }
    });
    Ok(())
}

fn sigterm() -> SigSet {
    SigSet::from_iter([Signal::SIGTERM])
}

fn interact(terminal: &mut DefaultTerminal, app: &mut App) -> anyhow::Result<()> {
    loop {
        terminal.draw(|frame| draw::draw(frame, app))?;
        // one search and one frame for all the keys that are waiting
        loop {
            if let Event::Key(key) = event::read()?
                && key.kind != KeyEventKind::Release
            {
                match app.press(key)? {
                    Act::Stay => {}
                    Act::Quit => return Ok(()),
                    Act::Edit(path, line) => {
                        let failure = edit(terminal, &app.root.join(path), line)?;
                        app.reload()?;
                        app.note = failure.or(app.note.take());
                    }
                }
            }
            if !event::poll(Duration::ZERO)? {
                break;
            }
        }
        app.settle()?;
    }
}

// gives the terminal to the editor and returns why that failed
fn edit(
    terminal: &mut DefaultTerminal,
    path: &Path,
    line: usize,
) -> anyhow::Result<Option<String>> {
    let Some(editor) = env::var_os("EDITOR").filter(|editor| !editor.is_empty()) else {
        return Ok(Some("EDITOR is not set".to_owned()));
    };
    let lent = LENT.lock();
    restore();
    // a shell, since EDITOR may hold arguments, which the editor then replaces
    let mut command = OsString::from("exec ");
    command.push(&editor);
    command.push(" \"$@\"");
    let mut shell = Command::new("sh");
    shell.arg("-c").arg(command).arg("sh");
    shell.arg(format!("+{line}")).arg(path);
    // the editor inherits the signals that are blocked as it starts
    sigterm().thread_unblock()?;
    let child = shell.spawn();
    sigterm().thread_block()?;
    let status = child.and_then(|mut child| {
        EDITOR.store(child.id() as i32, Ordering::SeqCst);
        let status = child.wait();
        EDITOR.store(0, Ordering::SeqCst);
        status
    });
    drop(lent);
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen)?;
    terminal.clear()?;
    let failure = match status {
        Ok(status) if status.success() => return Ok(None),
        Ok(status) => status.to_string(),
        Err(err) => err.to_string(),
    };
    Ok(Some(format!("{}: {failure}", editor.display())))
}
