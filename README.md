# orbit-shell

Interactive shell in Rust with an orbital UX — native pipes, persistent history, and a mission-style flight log.

## What makes it different

- **Orbital prompt** — `◉ ~/path ∿` with exit-code telemetry (`ready` · `stable` · `debris field · <code>`)
- **Trajectory preview** — piped commands show as `ls ══▶ grep ══▶ wc` before they run
- **Constellation tab completion** — completes built-ins, `$PATH` commands, and file paths
- **Comet trails** — ghost-text suggestions from history (press `→` to accept)
- **Flight log** — `flightlog` shows numbered missions with timestamps and duration
- **Native parsing** — pipes, `&&` / `||` / `;`, redirects, variables, `$(…)` and globs run in-process; loops, subshells and other advanced syntax fall back to `sh` (`cmd` on Windows)
- **Line editing** — up/down history and Ctrl+R search via rustyline

## Built-ins

| Command | Description |
|---------|-------------|
| `cd [dir]` | Change directory (no arg = home, `-` = previous, `~` and quotes work) |
| `ls [dir]` | List files (flags, files and multiple paths use the system `ls`) |
| `export NAME=value` | Set a variable (`export` alone lists them) |
| `unset NAME` | Remove a variable |
| `flightlog` / `log` | Show recent command history |
| `clear` / `cls` | Clear the screen |
| `exit [code]` / `dock` | Exit the shell (no code = last exit code) |
| `help` | Show built-in commands |

## Building

```bash
cargo build --release
cargo run
```

Install locally:

```bash
cargo install --path .
orbit-shell
```

## Showcase demo (for meetups)

Run the shell, then walk through these — each one shows off a different feature:

```text
help                              # orbital help screen
ls                                # built-in, prompt turns "stable"
ls | grep rs                      # trajectory preview fires
cd /tmp && pwd                    # chains run natively, so the cd sticks
cargo --version                   # external commands via PATH
false                             # prompt shows "debris field · 1"
flightlog                         # mission log with duration column
```

Or pipe the scripted demo:

```bash
cargo run --release < demo.txt
```

**Talking points while demoing:**

1. Type `fl` + **Tab** → constellation completion suggests `flightlog`
2. Run a command, start typing it again → **comet trail** ghost text appears; press `→` to accept
3. Chain with `|` → trajectory line prints before execution
4. Run `false` → prompt telemetry flips to debris field
5. `flightlog` → numbered missions with "3s ago" and "1.2s" duration

## Environment

| Variable | Default | Purpose |
|----------|---------|---------|
| `NO_COLOR` | unset | Disable ANSI styling |
| `ORBIT_HISTORY` | `~/.orbit_history` | rustyline history file |
| `ORBIT_FLIGHTLOG` | `~/.orbit_flightlog` | Mission log with timestamps |

## Roadmap

- ~~Orbital status bar~~ — exit-code telemetry in the prompt
- ~~Comet trails~~ — ghost text from history with `→` to accept
- ~~Constellation tab completion~~ — built-ins, PATH commands, and paths
- ~~Native parsing~~ — redirects, chains, variables and globs without `sh -c`
- ~~Builtin-aware pipelines~~ — `ls | grep` runs the Rust `ls`
- Aliases and a `~/.orbitrc` config file
