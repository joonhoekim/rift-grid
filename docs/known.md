# Known small things

Things found along the way that are understood but not worth fixing yet, so
nobody spends time finding them again. Each says what it looks like, why it
happens, and what to do about it for now. Fork features put off are in
[later.md](later.md); upstream behavior that meets the grid is in
[upstream.md](upstream.md).

## settings_native fails at 700x420 with scroll bars always shown

Seen 2026-12-09, upstream f1108e6 (0.8.11), macOS 27.2. Upstream has it too.

`cargo test --test settings_native -- --ignored --verify` fails with:

    Traditional keeps the window size at CGSize { width: 700.0, height: 420.0 }
      left: ... width: 704.0 ...
     right: ... width: 700.0 ...

It fails only when scroll bars take room beside the content: System Settings >
Appearance > Show scroll bars set to **Always** (`defaults read -g
AppleShowScrollBars` says `Always`), or set to automatic with a mouse attached.
With overlay scroll bars it passes.

Why: an always-shown scroll bar takes 17 pt beside the content, and the layout
tiles at the top of the Layouts page (413 pt for the six) hold their width over
the window's (compression resistance 750 against the window's 500). So the
page's narrowest width depends on the scroll bar style and on the layout's
editor. With an always-shown scroll bar the page needs 704 (sidebar 210 + 477 +
17): `setContentSize(700)` is taken, and the next layout pass, the first tile
click, brings the window back to 704. Settling the layout first only moves the
failure: from 704, Master Stack widens the window to 713. For a user: at the
Settings window's narrowest, with scroll bars always shown, choosing some
layouts widens the window.

For now, run the check with overlay scroll bars for that process alone; this
changes no setting:

    cargo test --test settings_native --no-run
    # then run the binary it names, with:
    <binary> --ignored --verify -AppleShowScrollBars WhenScrolling

A fix would give the window a narrowest width that fits the widest layout
editor with an always-shown scroll bar, so choosing a layout never has to widen
it. Reported upstream: [acsandmann/rift#747](https://github.com/acsandmann/rift/issues/747). Upstream's CI does not
run settings_native (`.github/workflows/rust.yml`), so it does not see this.

## overview_shortcuts_override_global_bindings_only_while_open fails for a while

Seen 2026-12-10, on `grid` after the merge of upstream 0.8.11.

`actor::input::tests::overview_shortcuts_override_global_bindings_only_while_open`
failed at `assert!(!key(120))` five times in a row over a few minutes, alone
and in the whole suite, then passed with the same tree, also alone and twice
in the whole suite. Nothing in the code changed between.

The test makes real key events with `CGEvent::new_keyboard_event` (F2), so a
likely cause is the machine's state at that moment, such as a modifier held or
a key remapper (kanata) in the middle of something. Not confirmed. If it
fails, run it again before looking at the code.
