# Security

trmbl watches where a person's data goes, and part of it runs as root. We treat security and privacy reports as the most important kind of report.

## Reporting a vulnerability

Please do not open a public issue for a vulnerability.

Report it privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability**. If you cannot use GitHub, use the contact form at [prlabs.si](https://prlabs.si/?topic=trmbl#contact) and say that it is a security report.

Include what you found, the trmbl version and build from the About page, your macOS version, and steps to reproduce it. We will confirm that we received the report, tell you what we find, and credit you in the release notes if you want.

## What counts

- Anything trmbl learned about a person's apps, network or data leaving the Mac.
- Anything that makes the helper run a command, load a firewall rule or write a file it was not meant to.
- Another user on the Mac, or a sandboxed app, reading what the helper reads, trmbl's stored history or its key.
- A way around the limits the README lists that makes them worse than stated. trmbl does not yet protect itself from other programs running as you, and the README says what such a program can do.
- An update that installs something other than the signed release.
- A block that trmbl shows as on but that does not hold, beyond the limits listed in the README.

## Supported versions

Fixes go into the latest release. trmbl updates itself, and the About page shows the build you are on.
