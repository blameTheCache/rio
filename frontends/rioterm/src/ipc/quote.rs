//! Custom: build a Windows command line whose `CommandLineToArgvW` parse is
//! exactly the argv we were given. `teletypewriter::create_pty` joins its
//! args with plain spaces, so IPC splits pass one pre-quoted line instead.

/// Quotes one argument per the MS C runtime / `CommandLineToArgvW` rules.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                // Backslashes before a quote are doubled; the quote escaped.
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    // Backslashes before the closing quote are doubled too.
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// `exe` followed by `args`, each quoted, joined by single spaces.
pub fn command_line(exe: &str, args: &[String]) -> String {
    std::iter::once(exe)
        .chain(args.iter().map(String::as_str))
        .map(quote_arg)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_simple() {
        assert_eq!(quote_arg("abc"), "abc");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("a b"), "\"a b\"");
        assert_eq!(quote_arg(r"C:\no\spaces"), r"C:\no\spaces");
    }

    #[test]
    fn quote_escapes_quotes_and_trailing_backslashes() {
        assert_eq!(quote_arg("q\"z"), r#""q\"z""#);
        assert_eq!(quote_arg(r"dir with space\"), r#""dir with space\\""#);
        assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
    }

    #[test]
    fn command_line_joins_quoted_parts() {
        let args = vec!["-File".to_string(), r"C:\a b\x.ps1".to_string()];
        assert_eq!(
            command_line("powershell", &args),
            r#"powershell -File "C:\a b\x.ps1""#
        );
    }

    #[cfg(windows)]
    fn split_like_windows(line: &str) -> Vec<String> {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

        let wide: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
        let mut argc = 0;
        // SAFETY: `wide` is NUL-terminated; the returned array holds `argc`
        // NUL-terminated strings and is freed with LocalFree below.
        unsafe {
            let argv = CommandLineToArgvW(wide.as_ptr(), &mut argc);
            assert!(!argv.is_null());
            let out = (0..argc as usize)
                .map(|i| {
                    let p = *argv.add(i);
                    let len = (0..).take_while(|&j| *p.add(j) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
                })
                .collect();
            LocalFree(argv as _);
            out
        }
    }

    #[cfg(windows)]
    #[test]
    fn quote_round_trips_via_commandlinetoargvw() {
        let exe = r"C:\Program Files\x\y.exe";
        let args: Vec<String> = [
            r"C:\Users\x\hcom pilot\a.ps1",
            "q\"z",
            r"dir\",
            r"dir with space\",
            "",
            "plain",
            r#"a\"b"#,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let mut expected = vec![exe.to_string()];
        expected.extend(args.iter().cloned());
        assert_eq!(split_like_windows(&command_line(exe, &args)), expected);
    }
}
