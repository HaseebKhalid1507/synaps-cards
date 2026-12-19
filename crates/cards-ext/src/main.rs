//! `cards-ext`: the `cards` Synaps extension's process (`docs/design.md` §1).
//!
//! The host spawns it from the plugin root (`.synaps-plugin/plugin.json`,
//! `extension.command`) and speaks the extension protocol on stdio
//! ([`rpc`]). It registers `ui` in `initialize`, which the model sees as
//! `cards_ui`, and answers each `tool.call` at once ([`tool`]): a card that
//! is showing, or a refusal. With the manifest's `blocks` config on, it
//! registers `block` too, the model's `cards_block` ([`block`],
//! `docs/blocks.md`): a batch of block ops validated, or refused. With
//! `pages` on, it registers `page`, the model's `cards_page` ([`page`],
//! `docs/pages.md`): on Unix, under a daemon that has proven itself its
//! parent, it owns that profile's page store. It needs only
//! `tools.register`: no hooks, no conversation access. One process serves
//! every session of a daemon, so the rate counters are kept per chat, in
//! tables bounded across chats ([`chats`]).
//!
//! The exit code is 0 at the end of input or after `shutdown`, and 1 when
//! the input broke off mid-frame (the host then starts it again).

mod block;
mod chats;
mod control;
#[cfg(unix)]
mod page;
mod rpc;
#[cfg(unix)]
mod sock;
mod tool;

use std::io;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut cards = tool::Cards::default();
    let served = rpc::serve(&mut input, &mut output, &mut cards, Instant::now);
    // A reload ends this process: the relay's socket goes with it.
    control::stop();
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cards: {e}");
            ExitCode::FAILURE
        }
    }
}
