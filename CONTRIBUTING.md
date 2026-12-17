# Contributing to Fitavox

Thanks for helping. Fitavox is a small project, so the process is simple.

## Reporting a bug

Open an issue with the **Bug report** template and include:

- what you did, what you expected and what happened;
- your distribution, GNOME version (`gnome-shell --version`) and the mode you used (screen, area, window, audio only);
- the output of `fitavox` started from a terminal, if it printed errors.

## Suggesting an idea

Open an issue with the **Feature request** template. Explain the problem you want solved before the solution.

## Adding or fixing a translation

All texts live in [`src/i18n.rs`](src/i18n.rs), one line per text: `(Portuguese, English, Spanish)`.

- To fix a translation, edit its line.
- To add a language, add a variant to `Lang`, a column to `TABLE`, and its code to `Lang::from_code`
  and the language list in `src/ui/prefs.rs`.

`cargo test` checks that no text is listed twice.

## Sending a change

1. Fork the repository and create a branch.
2. Build and run the checks:

   ```sh
   cargo build
   cargo test
   ./target/debug/fitavox --selftest-audio /tmp/a.mp3 3 both
   ./target/debug/fitavox --selftest-video /tmp/v.mp4 3
   ```

3. If you changed the interface, try it with `sh install.sh` and include a screenshot in the pull request.
4. Keep commits focused and describe *why* in the message.

## Style

- Rust 2024, formatted with `cargo fmt`.
- Every text shown to people goes through `tr(...)`.
- The visual identity (black display, reels, keys with LEDs, one signal orange `#ff5a1f`, monospace labels)
  is defined in [`data/style.css`](data/style.css); please keep new parts in that style.

By contributing you agree that your work is released under the [MIT license](LICENSE).
