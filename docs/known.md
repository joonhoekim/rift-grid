# Known small things

Things found along the way that are understood but not worth fixing yet, so
nobody spends time finding them again. Each says what it looks like, why it
happens, and what to do about it for now. Fork features put off are in
[later.md](later.md); upstream behavior that meets the grid is in
[upstream.md](upstream.md).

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
