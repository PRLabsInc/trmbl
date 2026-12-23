# Contributing

Thanks for helping with trmbl.

## Before you start

For anything larger than a small fix, open an issue first and describe what you want to change. It saves you from building something that does not fit.

Security and privacy problems do not belong in issues. See [SECURITY.md](SECURITY.md).

## Working on the code

You need a Mac on macOS 13 or later, Xcode and [rustup](https://rustup.rs).

```bash
cargo build
cargo test
```

Set `TRMBL_DATA_DIR` to an empty folder while you work, so a development build never touches your own trmbl history.

- What trmbl learns about a person's apps and network stays on their Mac. A change that adds a network call says so in the pull request and updates the table in `README.md`.
- trmbl says how it knows each thing. A guess is labeled as a guess.
- Tests and screenshots use made-up apps, servers and devices, never a capture from a real Mac. Use the documentation address ranges (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`) and `.example` names.
- Tests must be deterministic.
- Use maintained libraries for parsing, cryptography and file formats instead of writing your own.
- The code has no comments. Names carry the meaning. Keep it that way.
- Words in the app are plain and short. Say what happened and what the person can do.
- Every change a person can see gets a line in [CHANGELOG.md](CHANGELOG.md) under Unreleased: what they can now do, and what it cannot do yet.

## Pull requests

Keep a pull request to one change, and explain what it does and how you checked it. Anything that touches the helper, the firewall rules or the updater needs a note on how you tested it on a real Mac.

By contributing, you agree that your contribution is licensed under the Apache License 2.0, the license of this project.
