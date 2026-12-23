# Changelog

What changes in trmbl, newest first. Each entry says what you can now do, and what it cannot do yet.

Versions are written as `version (build)`, the same as on the About page.

## Unreleased

Nothing yet.

## 0.8.0 (44), 2026-12-24

### Added

- **Skydive is counted on its own.** OpenAI's Skydive ships inside the ChatGPT app, so build 43 counts it as ChatGPT. trmbl now lists Skydive as its own agent, marked as able to operate the Mac, with its own connections and its own count of times it ran. This was checked against the Skydive app's files on a Mac. It has not been checked while Skydive was running. Skydive's own history starts with the build that has this change. What it did before stays under ChatGPT.
- **Nine more package managers on the Installs page.** Deno, pipx, PDM, Conda (with mamba and micromamba), MacPorts, CocoaPods, Composer, NuGet through `dotnet`, and Maven. That makes 21. None of the nine has been run for real against trmbl yet; they are matched by name, and Maven by the Java program it starts. Gradle and Swift Package Manager are not covered.

## 0.8.0 (43), 2026-12-24

### Added

- **AI agents page.** How many connections each AI agent made, how many programs it started and how often it ran, hour by hour, with one line per company. Open an agent to see the programs it started and where they connected.
- **Agents added up per company.** Agents from one company are grouped under it with a company total.
- **A warning when an agent that can operate the Mac is running.** Agents that can see the screen and use the keyboard and mouse are marked. trmbl cannot tell whether you allowed it, or whether it is acting right now.
- **Installs page.** Every run of a package tool trmbl sees, who started it, and the servers the tool and the programs under it reached while it ran, split into the tool's own registry and everything else. Any server outside the registry can be blocked from the page.
- **Firewall page, with built-in block lists.** The Blocked page is now Firewall. It has two lists you can turn on: trackers and ads, and drop-off sites. The lists are inside trmbl and nothing is downloaded.
- **Keep counting from login.** A switch under About starts trmbl without a window when you log in.
- **Gaps are shown.** The AI agents page names each stretch when trmbl was not running, so a quiet hour is not mistaken for a missed one.
- **Blocks that hold.** Blocked addresses are kept in their own table, so they survive history being pruned or erased. The Firewall page says whether macOS's firewall is holding them.
- **Blocked servers are followed.** The names of blocked servers are looked up again every 15 seconds while trmbl is running, so a block follows a server to a new address.

### Changed

- **Fewer exceptions in the firewall.** DNS on port 53 is let through only to the servers your Mac is set to use. GitHub is no longer always let through, because updates come from `trmbl.prlabs.si`.
- **Wording.** Pages that said "counted while trmbl is open" now say "running". Closing the window never stopped the count; quitting does.
- **Screenshots** in the README were taken again from the current app.
- **README corrected.** A line-by-line check against the code fixed claims that were wrong or too strong: what the helper reads and writes, when the Look inside certificate is trusted and removed, what is hidden on screen, which files are not encrypted, and how a blocked connection ends.

### Known limits

- trmbl cannot block a single app or ask before an app connects. macOS allows that only to Apple-approved apps.
- A block list covers only servers this Mac has already sent to. An address the Mac has also used for something else is left alone.
- Programs are found by looking once a second, so a program or an install that starts and ends inside a second can be missed.
- trmbl cannot see which packages an install brought in, their versions, or which files an agent opened.
- Of the package tools, only npm has been run for real against trmbl. The others are matched by name.
- A block list counts only servers whose name trmbl read.
- The new firewall helper and the block lists have not yet been tried on a real Mac's firewall. Keep counting from login has not yet been tried on an installed build.

## 0.8.0 (42), 2026-12-19

- trmbl is open source under the Apache License 2.0.
- Fixed how a startup item is moved to the Trash.
