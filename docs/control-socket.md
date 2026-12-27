# Control socket

A local socket for scripts and tools of your own: list the tabs, read a screen, type into it, start a parked tab. Linux and macOS.

**Experimental.** `hello` answers with a protocol number, which goes up when a change would break an existing client.

## Turning it on

```toml
[control]
socket = true
```

It applies at once, no restart. Off, which is the default, there is no socket at all.

While it is on, **any program running as your user can type into your terminals**, and so run commands and answer an agent's permission prompts. The socket is a file only your user can open. Giverny never listens on the network.

The file is `$XDG_RUNTIME_DIR/giverny-control.sock`, or `giverny-control-<uid>.sock` in the temp directory where there is no `XDG_RUNTIME_DIR`. `giverny doctor` prints it.

## Talking to it

One JSON object per line, both ways. A request has an `op` and may have an `id`, which its answer repeats:

```
→ {"id":1,"op":"input","tab":4,"text":"run the tests","submit":true}
← {"id":1,"ok":true,"result":null}
← {"id":2,"ok":false,"error":"tab 9 is not running"}
```

| `op` | Fields | What it does |
|---|---|---|
| `hello` | | `protocol`, `version`, `pid`. |
| `tabs` | | The tabs document, below. |
| `watch` | | From here on, a `tabs` event now and at each change. |
| `screen` | `tab`, `history` | A tab's screen, with up to `history` rows of scrollback (at most 5000). |
| `follow` | `tab`, `history` | A `screen` event now and at each change, for one tab at a time. A null `tab` stops it. |
| `input` | `tab`, `text`, `submit` | Types one line, or pastes several. `submit` presses Enter after it. Escape bytes are dropped. |
| `keys` | `tab`, `keys` | Presses keys: `"escape"`, `"ctrl+c"`, `"shift+tab"`, `"up"`, `"1"`. |
| `start` | `tab` | Starts a parked tab: the shell, and its conversation if it had one. |
| `park` | `tab` | Parks a tab whose agent is at rest: its terminal closes, and `start` resumes the conversation. |

Events have no `id`: `{"event":"tabs","data":…}` and `{"event":"screen","data":…}`.

A **screen** is `tab`, `cols`, `rows`, `history` (how many of the lines are scrollback), `alt_screen`, `cursor` (line index and column, or null when hidden) and `lines`, one string per row with colours and styles as SGR sequences.

The **tabs** document has `categories` (`id`, `name`, `color`), `active`, `accounts`, `theme` (`name`, `bg`, `fg`, `cursor`, 16 `ansi` colours) and `tabs`, in rail order:

| Field | |
|---|---|
| `id`, `category`, `group` | `group` is shared by the terminals of one split row. |
| `title`, `cwd`, `branch` | As the rail shows them. |
| `status` | `running`, `parked` (not started) or `exited`. |
| `agent` | Null, or `kind` (`claude`, `codex`), `session` and `home`, its account directory (null for the default). |
| `state` | `none`, `idle`, `busy`, `needs_you` or `done`. |
| `unseen` | Something finished there that you have not looked at. |
| `parkable` | An agent at rest that `park` can close. |

Its `accounts` are the rail's usage meters: `agent`, `name`, `stale` (no reading in the last 30 minutes) and `windows`, each a `label`, the `percent` used, `critical` and `resets_at` in Unix seconds, or null.

Try it:

```sh
printf '{"op":"tabs"}\n' | socat -t1 - UNIX-CONNECT:$XDG_RUNTIME_DIR/giverny-control.sock
```
