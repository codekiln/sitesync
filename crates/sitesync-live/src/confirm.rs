//! The person agrees to a command's host writes once, in a terminal,
//! before the first write and before any agent stop.

use std::io::BufRead;

/// Print what the command may write and wait for `yes`. Without a terminal
/// the command is refused unless `--yes` was given. Returns whether the
/// person agreed.
pub fn ask(
    what: &[String],
    yes: bool,
    tty: bool,
    input: &mut dyn BufRead,
    out: &mut dyn std::io::Write,
) -> Result<bool, String> {
    let _ = writeln!(out, "This command may make these writes:");
    for w in what {
        let _ = writeln!(out, "  {w}");
    }
    if yes {
        let _ = writeln!(out, "--yes was given; going on.");
        return Ok(true);
    }
    if !tty {
        return Err(
            "this command asks before it writes to a host, and standard input is not a terminal; run it in a terminal, or give --yes"
                .into(),
        );
    }
    let _ = write!(out, "Type yes to go on: ");
    let _ = out.flush();
    let mut line = String::new();
    input
        .read_line(&mut line)
        .map_err(|e| format!("standard input: {e}"))?;
    Ok(line.trim() == "yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_terminal_the_command_is_refused() {
        let mut out = Vec::new();
        let r = ask(&["x".into()], false, false, &mut &b"yes\n"[..], &mut out);
        assert!(r.is_err());
    }

    #[test]
    fn only_yes_goes_on() {
        let mut out = Vec::new();
        assert!(ask(&[], false, true, &mut &b"yes\n"[..], &mut out).unwrap());
        assert!(!ask(&[], false, true, &mut &b"y\n"[..], &mut out).unwrap());
        assert!(!ask(&[], false, true, &mut &b""[..], &mut out).unwrap());
    }

    #[test]
    fn yes_given_on_the_command_line_needs_no_terminal() {
        let mut out = Vec::new();
        assert!(ask(&[], true, false, &mut &b""[..], &mut out).unwrap());
    }
}
