# Security Policy

## Supported versions

| Version | Supported |
|---|---|
| `0.1.x` | yes (development) |
| earlier | no |

## Reporting a vulnerability

Do **not** open a public issue for a security problem.

Report it privately through GitHub Security Advisories:

<https://github.com/Tesfamichael12/saccade-browser/security/advisories/new>

Include:

- affected version or commit;
- steps to reproduce;
- impact and any proof of concept;
- whether the issue involves credentials, cookies, traces or saved sessions.

We aim to acknowledge reports within five working days. Please allow time for a fix before public
disclosure.

## Security model and known limits

- Saccade treats page content as untrusted input. Marking it as untrusted is a mitigation, not a
  guarantee against prompt injection.
- Saved sessions and secret references are sensitive. Never commit them; prefer the operating
  system keychain.
- Password fields, cookies and authorization headers must be redacted before appearing in an
  observation, receipt, trace or error message. If you find a path that leaks them, report it.
- Saccade does not solve CAPTCHAs, bypass access controls or conceal automation.
- Third-party dependencies are checked in CI. If you report a dependency issue, include the
  package, version and advisory identifier.
