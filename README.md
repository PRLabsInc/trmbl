<div align="center">

<img src="assets/brand/trmbl-sticker.svg" alt="trmbl" height="96">

### See where your data is headed.

[![License](https://img.shields.io/badge/license-Apache_2.0-111111.svg)](LICENSE)
[![macOS 13+](https://img.shields.io/badge/macOS-13+-111111.svg)](#requirements)
[![Apple silicon and Intel](https://img.shields.io/badge/Mac-Apple_silicon_and_Intel-111111.svg)](#requirements)
[![Rust](https://img.shields.io/badge/built_with-Rust-111111.svg)](rust-toolchain.toml)

[Download](https://trmbl.prlabs.si) · [What it does](#what-it-does) · [Privacy](#what-leaves-your-mac) · [How it knows](#how-it-knows) · [Limits](#limits) · [Changelog](CHANGELOG.md) · [Build from source](#build-from-source) · [Website](https://trmbl.prlabs.si)

<a href="https://trmbl.prlabs.si"><img src="docs/screenshots/now.webp" alt="The Right now page: the apps sending data, a live line for each one, what was sent while the person was away, and a picker for each day of the month" width="820"></a>

</div>

---

trmbl is a Mac app that shows which app sent your data where, when and how much, in plain words, as it happens. It points out the sends that are worth a look and says why, and it can block any server, company or country for every app on the Mac. It counts the connections AI agents make and the programs they start, and shows where the package installs it saw connected.

What trmbl learns about your apps and your network is stored on your Mac and is not sent anywhere. The history is encrypted; [a few files beside it are not](#limits). It is free. There is no account and nothing to sign up for.

## What it does

| | |
| :--- | :--- |
| **Right now** | Every app that sent data in the last 20 seconds, how much, and the servers and companies that received it |
| **Apps, companies, servers** | Where each app's data went this hour, today, over 7 days or as far back as trmbl keeps history, which is 30 days unless you change it, with every server on a world map |
| **AI agents** | How many connections each AI agent made, how many programs it started and how often it ran, by hour and added up per company, with the programs it started and where they connected. It says when an agent that can operate the Mac is running |
| **Installs** | Each run of a package tool such as npm, pip or Homebrew: who started it, and which servers the tool and the programs under it reached while it ran, split into the tool's own registry and everything else |
| **Worth a look** | The odd ones, each with its reason: data sent in the open, a program running from a temporary folder, an address with no listed owner, a tracker |
| **Look inside** | Pick an app and trmbl tells you what it sends: a prompt, a photo, a location, an ID for your Mac. Contents are shown to you and never saved |
| **Firewall** | Block a server, a company or a country for every app, both ways, through macOS's own firewall. Turn on the built-in lists for trackers and ads and for drop-off sites. Save sets of blocks as profiles |
| **Ports** | What moves through Wi-Fi, Ethernet, USB-C, disks, the headphone jack and the microphone, each second, and which app is behind it. For sound, the app is named on macOS 14.2 or later |
| **Your network** | New devices (with the helper), a changed router, a copycat Wi-Fi, changed DNS or proxy settings |
| **This Mac** | New startup items, changed app signatures, sharing services that are on, and what was sent while you were away |

<table>
<tr>
<td width="50%"><img src="docs/screenshots/agents.webp" alt="The AI agents page: connections and programs started by each company's agents, one line per company, and a note that an agent that can operate the Mac is running"></td>
<td width="50%"><img src="docs/screenshots/installs.webp" alt="The Installs page: each install, who started it, its registry, and the servers it reached outside the registry"></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/app.webp" alt="One app's page: what it sent today, the servers it sends to and the kind of data"></td>
<td width="50%"><img src="docs/screenshots/servers.webp" alt="The Servers page with a world map of where the Mac sent data today and a list of servers with their risk"></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/look.webp" alt="The Worth a look page listing findings with the reason for each"></td>
<td width="50%"><img src="docs/screenshots/firewall.webp" alt="The Firewall page with a blocked server, a blocked company, the two built-in lists and saved profiles"></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/inside.webp" alt="Look inside reading what one app sends"></td>
<td width="50%"><img src="docs/screenshots/ports.webp" alt="The Ports page showing what moves through each port of the Mac"></td>
</tr>
</table>

Screenshots show made-up apps, servers and devices.

## Quickstart

### 1. Install

Download trmbl from [trmbl.prlabs.si](https://trmbl.prlabs.si), open the disk image and drag trmbl into Applications. After that it keeps itself up to date, and only installs updates signed by prlabs.

### 2. Open it

App counts, ports and history need nothing from you. trmbl starts counting when it opens and keeps counting after you close the window, from the menu bar, until you quit it. To count from the moment you log in, turn on **Keep counting from login** under About.

### 3. Say yes once, if you want more

| You get | trmbl needs |
| :--- | :--- |
| Which app sent how much, to which address, and what moves through each port | Nothing |
| Exact server names, whether data is encrypted, and blocking | Your password. It adds a small helper that runs as root. macOS asks again when the helper is updated or removed |
| What an app sends, in plain words | You to pick the app in Look inside. An app that checks certificates also needs you to allow trmbl's certificate, with your password |
| A note when something changes | Your yes to notifications, the first time there is something to say |

trmbl never asks for the microphone, camera, screen recording, location, contacts, accessibility or full disk access.

## What leaves your Mac

Nothing trmbl learns about your apps, your network or your data is sent to prlabs or to anyone else. There is no account, no analytics and no crash reporting.

trmbl does go online for these, and only these:

| When | Where | What is sent |
| :--- | :--- | :--- |
| A few seconds after it opens, then every few hours | `trmbl.prlabs.si` | A request for the newest version's signed description for your chip, made with macOS's own `curl`. The server sees your address and curl's version, and nothing else about you or your Mac |
| A newer version exists | `trmbl.prlabs.si` | A request for the update file. It is installed only if its size, checksum and signature match |
| Blocking is on | Your Mac's own DNS | The address of `trmbl.prlabs.si` is looked up, so a block does not cut off updates. Every address that name has is let through for every app |
| A server or company is blocked | Your Mac's own DNS | The names of the blocked servers are looked up every 15 seconds while trmbl is running, so a block follows a server to a new address |
| You use Look inside | Wherever the app you picked was already sending | That app's traffic passes through a reader on `127.0.0.1` on its way out. trmbl adds nothing to it |

As with any request, the server sees the IP address it came from. Automatic updates can be turned off on the About page. A copy you build yourself with `packaging/bundle.sh` makes the same update check.

How trmbl keeps to this:

- The process behind the window puts itself in a macOS sandbox that refuses its own internet connections, including DNS lookups, before the window opens. It then tries to connect and shows the refusal in Settings. If macOS will not apply the sandbox, trmbl runs without it and Settings says so. Update checks are made by a separate helper process.
- History is a SQLCipher database. Its key is locked to the Mac's Secure Enclave where there is one, and kept in the login keychain where there is not.
- The Look inside certificate is made fresh each time and its private key stays in memory. Your account trusts it only if you choose Allow for an app that shows nothing, and macOS asks for your password. Turn off removes it. If you quit trmbl while it is trusted, it stays in your keychain. It stops working within two days, and its key is gone as soon as trmbl quits.
- trmbl reads the Mac's serial number and hardware ID only to recognize them inside what apps send. They are not stored or sent.

## How it knows

| Layer | Source | Needs |
| :--- | :--- | :--- |
| App, process, size, time and address of each send | macOS network statistics for your apps, `nettop` for system services | Nothing |
| Which AI agent a program belongs to | The list in `data/agents.json`, matched against the program and each program above it in the chain that started it. An agent is matched by its app's identifier where that was checked on a real install, and otherwise by its app or program name | Nothing |
| Whether an AI agent can operate the Mac | A mark in `data/agents.json`, written by hand, for agents that offer a feature that sees the screen and uses the keyboard and mouse. trmbl shows it while that agent is running | Nothing |
| Package installs | The list in `data/installers.json`, matched against each new program's name and the word after it, such as `install`. The list of running programs is read once a second. Only the tool and that word are kept from the command | Nothing |
| Where an install connected | Every connection made by the tool, or by a program started under it, while the tool ran. Telling the registry from other servers goes by server name | Nothing. Without exact server names, most servers show as an address and trmbl says it cannot tell |
| Programs an AI agent started | The list of running programs, read once a second | Nothing |
| Likely server names | Links in how a program was started | Nothing |
| Bytes and packets in and out of Wi-Fi, Ethernet and other adapters | `netstat`, every second | Nothing |
| Samples in and out of the headphone jack, speakers and microphones, and the app using them on macOS 14.2 or later | CoreAudio stream format, measured rate and running state, every second. Nothing is recorded | Nothing |
| Bytes in and out of disks, SD cards and USB drives | IOKit disk driver counters, every second | Nothing |
| What is plugged into USB-C, HDMI, MagSafe and SD, and whether a camera is on | IOKit and CoreMediaIO. macOS keeps no byte count for these, so none is shown | Nothing |
| Connections coming in and going out, and open doors | Listening ports matched to live connections | Nothing |
| Your router, Wi-Fi, DNS and proxy settings | The Mac's system network store | Nothing |
| Devices on your network | The Mac's neighbor tables, read by the helper. trmbl never probes other devices | The helper |
| Exact server names, and whether the data is encrypted | Apple's `tcpdump`, reading every TCP and UDP packet the Mac sends | The helper |
| Blocking | Rules in macOS's own `pf` firewall, under the anchor `com.apple/trmbl` | The same helper |
| Built-in block lists | Servers trmbl classes as usage tracking or ad tracking, and the drop-off sites in `data/questionable.json`. The lists are inside the app and nothing is downloaded | The same helper |
| What was inside | A reader on `127.0.0.1` for an app, browser or Terminal you open through it | You to pick the app |

The helper is `si.prlabs.trmbl.reader`, a short shell script that runs as root from the moment you add it until Settings removes it. It keeps the addresses you chose to block loaded in the firewall, checks every 15 seconds that they are still there, puts them back if they are not, and tells trmbl what the firewall holds. It runs `tcpdump` on every TCP and UDP packet the Mac sends, up to 1,600 bytes of each, which is the whole packet on most networks, only while trmbl is there to receive them. It takes no commands. It reads one list of addresses in trmbl's folder, writes to two sockets there, and keeps four small files in `/var/run`. It also reads the Mac's DNS servers and neighbor tables, looks up `trmbl.prlabs.si`, and can turn macOS's firewall on and reload its rules.

Contents seen by Look inside are held in memory and gone when you quit. Only the kind of data and its field name are kept. Headers and JSON fields that look like passwords, cookies or keys are hidden on screen, and so are common key formats. A secret inside a plain form or text body is shown.

### Worth a look

A server is listed with the reason, so you can check it: no encryption, outdated encryption, drop-off and tunnel services, home or temporary servers, no listed owner, no name, an unusual port, an unsigned sender or one running from a temporary folder, steady timers, much more sent than received, trackers and ads, and VPN, proxy or Tor servers. Companies everyone knows are not questioned without a real reason. A reason is not proof of harm.

### Country, city and owner

The owner of an address is the network that announces it, from the list in `data/owners.bin.zst`. The country is where that network is registered, or where the block was given out, from RIR statistics in the `iptocc` crate. The city comes from DB-IP City Lite, packed into the app when it is built. All three are looked up on the Mac. A VPN on the Mac is found from the route to the internet, which sends nothing.

## Limits

- Nothing is counted while trmbl is not running. The AI agents page shows each stretch it missed. Closing the window does not stop the count; quitting does.
- Programs an AI agent starts are found by looking once a second, so one that starts and ends inside a second can be missed. On an agent that is also an editor, the count includes programs you started from it yourself. A program that connects and ends within a moment can be counted under its own name, not the agent's.
- trmbl says when an agent that can operate the Mac is running. It cannot tell whether you allowed it to, or whether it is doing so right now. macOS does not show a tool without Accessibility which program a click or key press came from.
- trmbl cannot see which files an AI agent opens or what it types and clicks. Seeing that takes permissions trmbl never asks for.
- An AI agent is known only if it is in `data/agents.json`. A program started by an agent and then handed to the system, so that nothing above it leads back to the agent, is not counted as the agent's.
- An agent that ships inside another app, as Skydive does inside ChatGPT, is listed as its own app and its own agent. trmbl knows when it is running. It cannot tell whether it is clicking or typing at that moment.
- Of the package tools, only npm has been run for real against trmbl. The others are matched by name and have not been tried. Gradle and Swift Package Manager are not in the list. `uv pip install` is not recognized, a tool run with no command word is missed, and a build that fetches packages, such as `cargo build`, is not counted as an install.
- An install is found by looking once a second, so one that starts and ends inside a second is missed. A program under it is tied to the install when it is seen running or when its connection is first seen, so one that ends before either can be missed. A tool started with an option that takes a value before its command word, such as a folder to work in, is not recognized. trmbl cannot see which packages came in, their versions, or what an install script read. Only the tools in `data/installers.json` are known.
- The built-in block lists have not been loaded into a real Mac's firewall yet. A site that later moves to an address a list blocks is stopped too.
- A built-in block list covers only servers this Mac has already sent to, by address, and only where trmbl read the server's name. A server on a list is blocked after its first contact, while trmbl is running. An address the Mac has also used for a server that is not on the list is left alone, so some listed servers stay reachable. Servers on a list are not looked up again, so one that moves to a new address is blocked after its next contact.
- trmbl looks for a new version only while its window is open, and a staged update installs when trmbl quits. Started at login and never opened, it does not update.
- trmbl cannot yet block a single app or ask before an app connects. That needs a part of macOS that only Apple-approved apps may use.
- Blocks work by address. They stay on when trmbl is closed, but a blocked server that moves to a new address is followed only while trmbl is running. A company's server that this Mac has never used is blocked after its first contact.
- Name lookups to the DNS servers your Mac is set to use are never blocked, so a block cannot take the whole Mac offline.
- A block can miss traffic sent through a proxy, iCloud Private Relay or Tor, and it can stop other sites that share a blocked address. trmbl says when one of those is on.
- A blocked connection going out is refused at once. One coming in gets no answer.
- trmbl does not protect itself from other programs running as you. Such a program could take the helper's socket and see every packet the Mac sends, change the block list, or read trmbl's history, for example by running `trmbl --watch`. The history key is tied to the Mac, not to the app.
- A staged update waits in a folder next to the app until you quit, and is not checked again before it is installed.
- A connection counts as coming in only when it reaches a port that this Mac is listening on. UDP without a fixed peer is shown as both ways, and UDP with one is shown as going out even when the other side started it.
- The adapter's count includes the address labels on every packet, about 66 bytes each, so it is always larger than what apps sent.
- A short system connection that opens and closes within one second can be missed.
- Without server names, a cloud host can stand for many companies. A company that rents its servers shows as the host until server names are on.
- The list of services in `data/services.json` is written by hand, so some services are missing.
- Apps that accept only their own certificates refuse Look inside.
- History is kept for 30 days unless you change it, and single sends for 7 days at most.
- Only the history database is encrypted. The list of blocked addresses, app icons and the browser profile Look inside uses are plain files in trmbl's folder, and an export is a plain file in Downloads.
- The app is not yet notarized by Apple, so macOS warns you the first time you open it.

## Requirements

A Mac with Apple silicon or an Intel chip, on macOS 13 or later.

## Build from source

You need Xcode, [rustup](https://rustup.rs), `python3`, `zstd` and `curl`.

```bash
git clone https://github.com/PRLabsInc/trmbl.git
cd trmbl
cargo test
./packaging/bundle.sh
```

The app lands in `dist/trmbl.app`. Set `ARCH=x86_64` for an Intel build; the default is Apple silicon. If that is not your Mac's own chip, run `rustup target add` for it first. Set `TRMBL_BUILD` to choose the build number.

The first build downloads the Rust crates in `Cargo.lock` and, once, the current DB-IP City Lite file, which it packs into `data/cities.zst`.

To run a development build without touching your own trmbl history:

```bash
TRMBL_DATA_DIR=/tmp/trmbl-dev cargo run
```

With `TRMBL_DATA_DIR` set, trmbl keeps its database key in a plain file in that folder, so use it only for test data. A `cargo run` build does not update itself, and its map has no cities until `data/cities.zst` has been built.

### Updating the address owner list

`data/owners.bin.zst` is packed from `ip2asn-combined.tsv.gz` by [iptoasn.com](https://iptoasn.com). The app never downloads it. To update it, download a newer file and run:

```bash
python3 tools/pack_owners.py ip2asn-combined.tsv.gz data/owners.bin.zst
```

## How it is built

| Part | What it is |
| :--- | :--- |
| `src/ui` | The window, in Rust with [GPUI](https://www.gpui.rs) |
| `src/capture` | Readers for network statistics, `nettop`, `tcpdump` output and QUIC first packets |
| `src/ledger.rs`, `src/store.rs` | What was sent, by app, server and kind, in an encrypted SQLite database |
| `src/risk.rs`, `src/classify.rs`, `src/kinds.rs` | Why a send is worth a look, and what kind of data it was |
| `src/inspect.rs` | Look inside: what it recognizes in what an app sends |
| `src/relay.rs`, `src/blocks.rs` | The root helper, the firewall rules, the Look inside reader and the update helper |
| `src/agents.rs` | Which programs are AI agents, what they started and how often |
| `src/installs.rs` | Which programs are package installs, and what belongs to each one |
| `src/netwatch.rs`, `src/macwatch.rs` | Your network and this Mac |
| `src/update.rs` | Signed self-update |
| `native/` | Objective-C and Swift for the menu bar, ports, network counters, Wi-Fi, notifications, app signatures, the sandbox, starting at login and the Secure Enclave |
| `data/` | Hand-written lists of services, apps, AI agents, package tools and VPN networks, and the packed owner list |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report security and privacy problems privately, as described in [SECURITY.md](SECURITY.md).

## License

trmbl is licensed under the [Apache License 2.0](LICENSE). Third-party material is listed in [NOTICE](NOTICE). The trmbl name and logo are trademarks of prlabs, Inc.

Made by [prlabs, Inc.](https://prlabs.si)
